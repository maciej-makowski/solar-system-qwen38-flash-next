# solar-wasm

**Live demo:** https://maciej-makowski.github.io/solar-system-qwen38-flash-next/

A 3D N-body gravity simulator. All physics and rendering run in Rust compiled to WebAssembly; the browser gets raw WebGL2, no engine, no libraries. Physics uses real units (AU, days, solar masses), a symplectic velocity-Verlet integrator, optional 1PN relativistic correction, and initial conditions taken from published sources.

The full derivation of every formula, constant, and preset is in [PHYSICS.md](PHYSICS.md).

## Run it

```
wasm-pack build --target web --release   # pkg/ is committed, so this is only needed after src changes
python3 -m http.server 8090
# open http://localhost:8090/index.html
```

WebAssembly modules need a real origin; opening index.html from the filesystem will fail.

## Controls

- Drag: rotate camera. Right-drag: pan. Wheel: zoom. Double-click a body: follow it.
- Presets: solar system (JPL J2000 elements), figure-eight three-body, binary star with circumbinary planet, Sun-Earth L1 station on a Lyapunov orbit, retrograde moon (stable) vs prograde moon (ejects).
- Editor: edit every body's mass and state vector live; add or remove bodies; change the timestep.
- Toggles: 1PN (GR) correction, trails, ecliptic grid, labels. HUD shows simulated time, energy drift, and fps.

## Tests

```
cargo test --lib
```

16 tests covering energy conservation, Kepler's third law, Mercury's GR perihelion precession (within 2.5% of the analytic rate), L1 station stability over 5 years, and the prograde/retrograde moon stability split.

## Layout

- `src/physics.rs` — Vec3, acceleration (Newton + EIH 1PN), Verlet step, energy
- `src/elements.rs` — Keplerian elements to state vectors (Kepler's equation solver)
- `src/presets.rs` — initial conditions and the L1 Lyapunov orbit search
- `src/camera.rs` — perspective orbit camera
- `src/render.rs` — WebGL2 renderer: glow sprites, trail ribbons, starfield, two-pass bloom
- `src/ui.rs`, `src/app.rs` — DOM editor, HUD, rAF loop
