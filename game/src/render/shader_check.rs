//! Not retail: compile the remaster shaders the way Bevy does (wesl imports and `@if`, then naga), so a shader that the
//! GPU would reject fails `cargo test` instead of a release build. Bevy does not re-export `wesl` or `naga`; the test
//! uses the same versions Bevy already builds (`game/Cargo.toml` dev-dependencies).

use std::collections::HashMap;
use std::path::PathBuf;

use wesl::syntax::{ModulePath, PathOrigin};
use wesl::{CompileOptions, Resolver};

struct Roots {
    engine: PathBuf,
    remaster: PathBuf,
    /// Crate name (`bevy_pbr`) to the crate root that holds `src/`.
    crates: HashMap<String, PathBuf>,
}

fn registry_crates() -> HashMap<String, PathBuf> {
    let mut home = std::env::var_os("CARGO_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap()).join(".cargo"));
    if !home.join("registry/src").is_dir() {
        home = PathBuf::from("/usr/local/cargo");
    }
    let src = home.join("registry/src");
    let mut crates = HashMap::new();
    let Ok(hashes) = std::fs::read_dir(&src) else { return crates };
    for hash in hashes.flatten() {
        let Ok(entries) = std::fs::read_dir(hash.path()) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            let Some((crate_name, ver)) = name.rsplit_once('-') else { continue };
            if !ver.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            if path.join("src").is_dir() {
                crates.insert(crate_name.to_string(), path);
            }
        }
    }
    crates
}

impl Roots {
    fn new() -> Self {
        let game = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        Self { engine: game.join("src"), remaster: game.join("../mods/remaster/shaders"), crates: registry_crates() }
    }

    fn read(&self, path: &ModulePath) -> Result<String, wesl::error::ResolveError> {
        let file = match &path.origin {
            PathOrigin::Package(pkg) if pkg == "openprocyon" => self.engine.join(format!("{}.wesl", path.components.join("/"))),
            PathOrigin::Package(pkg) => {
                let root = self.crates.get(pkg).ok_or_else(|| wesl::error::ResolveError::ModuleNotFound(path.clone(), format!("no crate {pkg}")))?;
                root.join("src").join(format!("{}.wesl", path.components.join("/")))
            }
            PathOrigin::Absolute => {
                let name = path.components.last().ok_or_else(|| wesl::error::ResolveError::ModuleNotFound(path.clone(), "empty path".into()))?;
                self.remaster.join(format!("{name}.wesl"))
            }
            _ => return Err(wesl::error::ResolveError::ModuleNotFound(path.clone(), "relative path reached the resolver".into())),
        };
        std::fs::read_to_string(&file).map_err(|_| wesl::error::ResolveError::ModuleNotFound(path.clone(), file.display().to_string()))
    }
}

impl Resolver for Roots {
    fn resolve_source<'a>(&'a self, path: &ModulePath) -> Result<std::borrow::Cow<'a, str>, wesl::error::ResolveError> {
        let path = self.canonical_path(path);
        if matches!(&path.origin, PathOrigin::Package(pkg) if pkg == "constants") {
            // The same virtual module Bevy's shader resolver serves (`MATERIAL_BIND_GROUP` is 3).
            // Values Bevy puts on the mesh view (`light.rs`, not webgl): 10 directional lights, 4 cascades, 8 rect lights.
            return Ok(std::borrow::Cow::Borrowed(
                "const MATERIAL_BIND_GROUP = 3u;\nconst MAX_DIRECTIONAL_LIGHTS = 10u;\nconst MAX_CASCADES_PER_LIGHT = 4u;\nconst MAX_RECT_LIGHTS = 8u;\n",
            ));
        }
        Ok(std::borrow::Cow::Owned(self.read(&path)?))
    }

    /// Wesl joins an import onto the importing package (`openprocyon/bevy_pbr::render::...`). Bevy keeps the last
    /// package name (`shader_cache.rs`).
    fn canonical_path(&self, path: &ModulePath) -> ModulePath {
        match &path.origin {
            PathOrigin::Package(pkg) if pkg.contains('/') => {
                ModulePath { origin: PathOrigin::Package(pkg.rsplit('/').next().unwrap().to_string()), components: path.components.clone() }
            }
            _ => path.clone(),
        }
    }
}

fn options(bindless: bool) -> CompileOptions {
    let mut options = CompileOptions { imports: true, condcomp: true, visibility: false, validate: false, sourcemap: false, ..Default::default() };
    options.constants.set("MATERIAL_BIND_GROUP", 3u32);
    for flag in [
        "VERTEX_POSITIONS",
        "VERTEX_NORMALS",
        "VERTEX_UVS_A",
        "VERTEX_COLORS",
        "VERTEX_OUTPUT_INSTANCE_INDEX",
        "NORMAL_PREPASS_OR_DEFERRED_PREPASS",
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3",
        "AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6",
    ] {
        options.features.flags.insert(flag.into(), true.into());
    }
    options.features.flags.insert("BINDLESS".into(), bindless.into());
    options
}

/// Wesl-compile `module`, then naga-validate the WGSL. `bindless` is the `@if(BINDLESS)` flag (the release build's path).
fn validate(roots: &Roots, module: ModulePath, bindless: bool) -> Result<(), String> {
    let compiled = wesl::compile(&module, &options(bindless), roots).map_err(|e| e.to_string())?;
    let source = compiled.to_string();
    let parsed = naga::front::wgsl::parse_str(&source).map_err(|e| format!("{e}\n--- composed ---\n{source}"))?;
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&parsed)
        .map(|_| ())
        .map_err(|e| format!("{e}\n--- composed ---\n{source}"))
}

fn remaster_module(stem: &str) -> ModulePath {
    ModulePath { origin: PathOrigin::Absolute, components: vec!["shaders".into(), stem.into()] }
}

#[test]
fn naga_rejects_dividing_a_matrix_by_a_scalar() {
    let src = "\
@fragment
fn fragment() -> @location(0) vec4<f32> {
    let m = mat3x3<f32>(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0));
    let inv = m / 2.0;
    return vec4<f32>(inv[0], 1.0);
}
";
    let parsed = naga::front::wgsl::parse_str(src).expect("the divide parses; validation rejects it");
    let err = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&parsed).expect_err("WGSL has no matrix/scalar divide");
    let text = err.emit_to_string(src);
    assert!(text.contains("Divide") && text.contains("Matrix"), "{text}");
}

#[test]
fn remaster_shaders_compile_for_the_gpu() {
    let roots = Roots::new();
    assert!(roots.remaster.join("asteroid.wesl").is_file(), "mods/remaster/shaders from {}", roots.remaster.display());
    assert!(roots.crates.contains_key("bevy_pbr"), "bevy_pbr sources in the cargo registry");
    let mut failed = Vec::new();
    for entry in std::fs::read_dir(&roots.remaster).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("wesl") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        // A shader that branches on BINDLESS is checked both ways. The others are plain extensions, compiled with the
        // flag off: their `base_color_texture` import exists only in that branch of `pbr_bindings`.
        let variants = if text.contains("@if(BINDLESS)") || text.contains("@if(!BINDLESS)") { vec![false, true] } else { vec![false] };
        for bindless in variants {
            let label = format!("{stem}.wesl bindless={bindless}");
            if let Err(err) = validate(&roots, remaster_module(&stem), bindless) {
                failed.push(format!("{label}\n{err}"));
            }
        }
    }
    assert!(failed.is_empty(), "shader validation failed:\n\n{}", failed.join("\n\n"));
}

/// The engine vertex stages of the asteroid look, which the mod shader does not include.
#[test]
fn asteroid_vertex_stages_compile_for_the_gpu() {
    let roots = Roots::new();
    for name in ["asteroid_vertex", "asteroid_prepass"] {
        let module = ModulePath { origin: PathOrigin::Package("openprocyon".into()), components: vec!["render".into(), name.into()] };
        validate(&roots, module, true).unwrap_or_else(|err| panic!("{name}.wesl\n{err}"));
    }
}
