// Not retail: how a sail of the render profile bellies out and folds, on the GPU (game/src/render/sails.rs, our own work under the
// project licence). The engine ships this stage, since it moves the mesh the engine cut (`subdivide`); the mod's `shaders/sail.wesl`
// only draws the cloth. The math repeats `belly`, `furled` and `fanned` in sails.rs, and `ripple_lift` / `ripple_open` when
// `motion` is set. Those stay the tested reference: keep them alike.
//
// Per vertex (mesh-local space, rest shape = the mesh's own position and normal) the cut mesh carries eight rows of fold data
// (`fold_rows`, at shader locations 8 to 15, `SailFoldIn`):
//   (pin, top, span, rim), (gradient of pin xyz, 1 for a fan point), (gradient of span xyz, 0), the quaternion that swings the
//   point about its pivot onto the line the fan closes onto (`FanPoint::shut`), the direction the cloth bellies out along (xyz:
//   the cloth's facing there, one way for both its layers; here because the depth and shadow passes get no normals), then for a
//   fan point its fan's pivot, plane normal and where the pivot goes when the fan is shut (xyz each).
// What is the sail's own is at its row (the mesh instance's tag) in two buffers shared by every sail, so sails of one texture
// share one material and batch.
// On a cut sail the mesh's own normals are the welded normals across adjacent triangles of one layer, each layer facing its
// own way, and vertices that share an edge carry the same position and the same fold, so the panels stay closed. The bulge and
// the fold tilt and turn them (`tilted`).
// The normals follow the bulge and the fold analytically (gradients baked once), so nothing is rebuilt on the CPU.

// What moves, a row for every sail (`STATE` in sails.rs): x the ship's smoothed share of full speed, y the sail's clock, z how far
// the cloth bellies (mesh units, already eased out while folding), w how far it is folded (0 open .. `furl`)
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<storage, read> sail_state: array<vec4<f32>>;
// What stays, two rows for every sail (`INFO` in sails.rs): (phase, size in mesh units, 1 when the mesh carries fold data,
// this sail's energy strength), (pattern cells per UV unit along u and v, pleats, pleat depth in mesh units)
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var<storage, read> sail_info: array<vec4<f32>>;
// The profile's numbers (`SailGlowUniform`). The vertex stage reads `ripple` (x `motion`, y `motion_speed`) and `energy.z`
// (`furl`, so the ripple can ease out). With `motion` 0 the shape below is unchanged.
struct SailGlow {
    color: vec4<f32>,
    params: vec4<f32>,
    sun: vec4<f32>,
    energy: vec4<f32>,
    ripple: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> sail: SailGlow;

struct SailFoldIn {
    @location(8) r0: vec4<f32>,
    @location(9) r1: vec4<f32>,
    @location(10) r2: vec4<f32>,
    @location(11) shut: vec4<f32>,
    @location(12) n: vec4<f32>,
    @location(13) pivot: vec4<f32>,
    @location(14) plane: vec4<f32>,
    @location(15) to_mast: vec4<f32>,
}

struct Folded {
    position: vec3<f32>,
    normal: vec3<f32>,
}

// `Quat::IDENTITY.slerp(q, a)` for a turn `q` of at most half a turn (w >= 0, as `Quat::from_rotation_arc` gives)
fn turn_part(q: vec4<f32>, a: f32) -> vec4<f32> {
    let half = acos(clamp(q.w, -1.0, 1.0));
    let s = sin(half);
    if s < 1.0e-5 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let h = half * a;
    return vec4<f32>(q.xyz / s * sin(h), cos(h));
}

fn rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

// `n` tilted by the gradient `g` of a displacement along it (only the part of `g` across the surface tilts it)
fn tilted(n: vec3<f32>, g: vec3<f32>) -> vec3<f32> {
    return normalize(n - (g - n * dot(n, g)));
}

// The rest point `p` with its shading normal `rest_normal` (any where the pass draws no normals), with its fold rows `f`, of the
// sail at `row`, bellied out and folded as the sail is now.
fn fold(p: vec3<f32>, rest_normal: vec3<f32>, f: SailFoldIn, row: u32) -> Folded {
    var out: Folded;
    out.position = p;
    out.normal = rest_normal;
    let info = sail_info[2u * row];
    let shape = sail_info[2u * row + 1u];
    if info.z < 0.5 {
        return out;
    }
    let n = f.n.xyz;
    let r0 = f.r0;
    let r1 = f.r1;
    let r2 = f.r2;
    let pin = r0.x;
    let top = r0.y;
    let state = sail_state[row];
    let amp = state.z;
    let a = state.w;

    // sails.rs `belly`: a slow breath plus ripples running across, slacker with little wind
    let size = max(info.y, 1.0e-3);
    let wind = state.x;
    let phase = info.x;
    let clock = state.y;
    let k = 6.0 / size;
    let arg = 3.3 * clock - k * (p.y + 0.6 * p.x) + phase;
    let w = 0.3 + 0.7 * wind;
    let belly = (0.65 + 0.25 * sin(1.1 * clock + phase) + 0.12 * sin(arg)) * w;
    let d_belly = w * 0.12 * cos(arg) * -k * vec3<f32>(0.6, 1.0, 0.0);
    // With `ripple.x` at 0 these two stand, so a profile that does not set `motion` is unchanged. Not retail: one slow
    // wave on top of `belly`, only on the outward side (`ripple_lift` in sails.rs), easing out as the sail furls
    // (`ripple_open`). The same billow direction, so a seam does not open. Edges stay pinned (`pin` is 0 there).
    var billow = n * (amp * pin * belly);
    var bent = tilted(rest_normal, amp * (belly * r1.xyz + pin * d_belly));
    if (sail.ripple.x > 0.0) {
        let peak = sail.energy.z;
        // `ripple_open`: gone at `furl`. The divide stays inside the test so a sail that never furls (`furl` 0) does not divide by it.
        var open = 1.0 - a;
        if (peak > 1e-4) {
            open = 1.0 - a / peak;
        }
        let travel = sail.ripple.x * size * max(open, 0.0);
        let kr = 6.2831853 / size;
        let rarg = phase + clock * sail.ripple.y - kr * (p.y + 0.6 * p.x);
        let rs = sin(rarg);
        let rc = cos(rarg);
        let ripple = 0.5 * (1.0 + rs);
        let along = amp * belly + travel * ripple;
        billow = n * (pin * along);
        bent = tilted(rest_normal, along * r1.xyz + pin * (amp * d_belly + 0.5 * travel * rc * (-kr) * vec3<f32>(0.6, 1.0, 0.0)));
    }

    if r1.w > 0.5 {
        // sails.rs `fanned`: the point swings about its fan's pivot onto the closing line, the pivot slides onto the mast and
        // the cloth between the ribs zig-zags out of the fan's plane
        let pivot = f.pivot.xyz;
        let plane = f.plane.xyz;
        let to_mast = f.to_mast.xyz;
        let span = r0.z;
        let rim = r0.w;
        let d = p - pivot;
        let q = turn_part(f.shut, a);
        let pleats = shape.z;
        let depth = shape.w;
        let wave = fract(span * pleats);
        let tri = 4.0 * abs(wave - 0.5) - 1.0;
        out.position = pivot + to_mast * a + rotate(q, d) + plane * (depth * a * rim * tri) + billow;
        let d_tri = 4.0 * sign(wave - 0.5) * pleats;
        // rim = |d| / the fan's longest rib, so its gradient is d * rim / |d|^2 (none at the pivot itself, where d is 0)
        let d_rim = d * (rim / max(dot(d, d), 1.0e-8));
        let pleat = depth * a * (rim * d_tri * r2.xyz + tri * d_rim);
        out.normal = rotate(q, tilted(bent, pleat));
    } else {
        // sails.rs `furled`: rolled up toward the top edge (the yard), the height under it squeezed by the fold
        let b = p + billow;
        out.position = vec3<f32>(b.x, top - (top - b.y) * (1.0 - a), b.z);
        out.normal = normalize(vec3<f32>(bent.x, bent.y / max(1.0 - a, 0.02), bent.z));
    }
    return out;
}
