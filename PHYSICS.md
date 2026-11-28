# Physics of solar-wasm

Everything in the simulation runs on the same three units: length in AU, time in days, mass in solar masses. Every formula below is written so those units cancel the constants out, and the code (`src/physics.rs`) matches this file line for line.

## Units and constants

In AU / day / M_sun, Newton's constant is the square of the Gaussian gravitational constant:

```
G = k^2 = 2.9591220828559115e-4  AU^3 / (M_sun * day^2)
```

This is exact by definition of the Gaussian constant, so a circular orbit at 1 AU with a 1 M_sun central body has period 365.25689 days (one sidereal year), which the Kepler-third-law test reproduces.

The speed of light in the same units:

```
c = 299792.458 km/s * 86400 s/day / 1.495978707e8 km/AU ≈ 173144 AU/day
```

`c` appears only inside the 1PN correction, always as `1/c^2`, so relativistic effects are of order `GM/(rc^2)` ~ 1e-8 for Earth. They matter for Mercury's perihelion and nothing else in the solar system.

## The Newtonian force with softening

For bodies i and j separated by `dr = p_j - p_i`, the pairwise force uses Plummer softening:

```
r^2 -> r2 = |dr|^2 + eps^2
a_i += G * m_j * dr / (r2 * sqrt(r2))
a_j -= G * m_i * dr / (r2 * sqrt(r2))
```

Without softening the acceleration blows up as 1/r^2 during close encounters, and a fixed-step integrator would either explode or need absurdly small `dt`. The Plummer form replaces the singularity with a smooth floor: at r = 0 the force is zero, and for r >> eps it matches Newton to O(eps^2/r^2). Default `eps` is 1e-4 AU (about 15,000 km) for the solar system, small enough that no planet is inside it, large enough to tame any numerical collision. The softening test checks that two bodies at a separation of 1e-12 AU produce bounded acceleration instead of ~1e24.

## Velocity Verlet

The integrator (`System::step`) is velocity Verlet:

```
v_i(t + dt/2) = v_i(t) + a(t) * dt/2
p_i(t + dt)   = p_i(t) + v_i(t + dt/2) * dt
a(t + dt)     = accel(positions at t + dt)
v_i(t + dt)   = v_i(t + dt/2) + a(t + dt) * dt/2
```

Derivation sketch. Taylor-expand position and velocity over half a step:

```
p(t+h) = p(t) + h*v(t) + h^2/2*a(t) + O(h^3)
v(t+h) = v(t) + h/2*(a(t) + a(t+h)) + O(h^3)
```

Substituting `v(t+h/2)` for the velocity and the half-step kick form gives exactly the scheme above. It is second order (local error O(h^3), global O(h^2)), time-reversible, and symplectic: it preserves the phase-space volume element dp dq exactly. Symplecticity is why energy behaves the way the HUD shows. Energy is not conserved step-by-step by a symplectic integrator; instead it oscillates around the true value with amplitude O(h^2) and **no secular drift**. The energy test runs about 317 years of an eccentric orbit at `dt = 0.005` days and sees relative error below 1e-8, entirely oscillatory. The HUD prints `(E - E_0)/|E_0|`, which is the cheapest available integrator health meter.

The alternative, RK4, would track the trajectory more accurately over a single orbit but leaks energy monotonically, and planets spiral in or out over simulated centuries. For orbits you integrate for thousands of periods, symplectic always wins.

## 1PN correction (the GR toggle)

With the "1PN (GR)" checkbox on, the pairwise factor gains one multiplicative term. The code uses the pairwise form of the Einstein-Infeld-Hoffmann acceleration (Rein & Liu 2012, eq. for two-body reduction), in our units:

```
f = G / (r2 * sqrt(r2)) * (1 + corr)

corr = 1/c^2 * [ 4G(m_i + m_j)/r
               - v_i^2
               - 2 v_j^2
               + 4 v_i . v_j
               + 3/2 (dr . v_j)^2 / r2 ]
```

The first term inside the bracket is the potential-energy contribution, the next three are velocity corrections from the relativistic kinetic energy and the gravitomagnetic interaction, and the last one comes from the acceleration of the field. The leading effect on a test particle around a mass M is an effective `+GM L^2/(r^3)`-type term in the radial equation, where L is the specific angular momentum, which is precisely what makes closed Keplerian ellipses precess.

The Newtonian path pays nothing for this: with `pn = false`, `1/c^2` is set to 0 and the bracket collapses to zero.

### What 1PN buys you: Mercury

Mercury's perihelion advances by

```
dw/dt (per orbit) = 6 pi G M / (c^2 a (1 - e^2))
```

about 43 arcseconds per century for the real orbit. The test integrates Sun + Mercury only (so no planetary perturbations pollute the signal), finds successive perihelion passages by tracking local minima of r, and sums the angle between them over 200 years:

- analytic prediction: `5.7050e-9 rad/day`
- measured from the integrator: `5.849e-9 rad/day`

2.5% error. The residual is mostly that the test measures mean-anomaly precession in the fixed frame while the formula assumes a slowly precessing osculating ellipse, plus O(h^2) integration error at `dt = 0.02` days. It is not exactly the textbook number, but it is the right physics at the right magnitude: Newton-only Mercury does not precess at all (the test subtracts the Newtonian run to prove it).

## Center-of-mass frame

`zero_momentum()` shifts all positions so the center of mass sits at the origin and subtracts the center-of-mass velocity from every body. Without this, the barycenter drifts on a straight line determined by any rounding in the initial conditions, and the camera (which frames bodies around the origin) would watch the whole system slide out of view. Total momentum after this is below 1e-12 in all presets, checked by test.

## Presets: how each set of numbers was made

### Solar system (J2000)

Positions and velocities come from Standish's "Keplerian Elements for Approximate Ephemerides of the Major Planets" (JPL): osculating elements at J2000, epoch 2451545.0 TT. `src/elements.rs` converts them to state vectors:

1. Solve Kepler's equation `M = E - e sin E` for eccentric anomaly E by Newton iteration (converges in under 6 iterations for e < 0.3).
2. Build the perihelion-plane coordinates `(a(cos E - e), a sqrt(1-e^2) sin E)` and the matching velocity with the vis-viva speed.
3. Rotate by argument of periapsis, inclination, and longitude of ascending node into ecliptic coordinates.

The result is barycentric after `zero_momentum()`. Inclinations are real: Mercury's 7 degrees is visible when you rotate the camera edge-on to the ecliptic grid.

### Figure-eight three-body

The Chenciner-Moore choreography (2002, discovered numerically by Moore in 1993). Three equal masses chase each other around a figure eight with perfect symmetry. In dimensionless units G = m = 1:

```
p1 = (0.9700043, -0.24308753), p2 = -p1, p3 = (0, 0)
v1 = v2 = (0.466203724, 0.432985899), v3 = -2 v1
```

The system has zero total angular momentum and energy -1.436722334. To use it here, scale lengths by L = 1 AU and masses to m = 0.02 M_sun; velocities then scale by `sqrt(G m / L)` and time by `L / v_scale`. The test integrates ~8000 days (several periods) and checks both energy conservation (error < 1e-6) and that the choreography stays bounded (max radius < 2.5 AU). This is the most famous exact solution in celestial mechanics, and it lives entirely on the unstable knife-edge of the three-body problem: perturb the velocities by 1e-3 and it falls apart into a chaotic scatter within a few periods. Try editing a velocity in the editor and watching it dissolve.

### Binary star + circumbinary planet

Two stars (1.0 and 0.5 M_sun) on a circular 1 AU orbit about their barycenter, each at its mass-weighted radius with the circular two-body speed `sqrt(G(m1+m2)/a)` split by the mass ratio. A 1e-3 M_sun planet starts at 5 AU (about 4.7 binary separations) on a circular orbit tilted 8 degrees from the binary plane. Above roughly 3-4 separations, P-type orbits around both stars are long-term stable (Holman & Wiegert criterion); Kepler-16 and the real circumbinary planets sit at similar ratios. The planet's inclined orbit visibly nods against the ecliptic grid.

### Sun-Earth L1 station

The restricted three-body problem: barycentric circular Sun + Earth, plus a massless station. The collinear equilibrium satisfies, in rotating units with separation 1 and total mass 1 (mu = m_Earth / m_total):

```
f(x) = x - (1-mu)/x^2 + mu/(1-x)^2 = 0,   L1 at 0 < x < 1
```

Newton iteration from the Hill approximation `x ≈ 1 - (mu/3)^(1/3)` lands on x = 0.9900263 after a few steps, about 0.00997 AU sunward of Earth.

**But L1 is a saddle point.** Sitting exactly on it is unstable: the unstable manifold grows at roughly one e-folding per year, so the station must be placed on the periodic Lyapunov orbit whose unstable component is cancelled. Finding that orbit was the hardest part of this project, and two approaches failed before one worked:

1. **Perpendicular-return shooting.** Start offset from L1 along the Sun-Earth line with a guessed co-orbital speed; integrate half a period; adjust the guess until the trajectory crosses the line perpendicularly again (a periodic orbit must). This fails because near-Keplerian orbits return perpendicularly for almost *any* speed: the criterion is degenerate and its root is a flat plateau buried in noise.
2. **Long-horizon cost.** Minimize max(station-Earth distance) over 5 years by bisection. Also fails: exponential sensitivity amplifies floating-point round-off (e^(lambda*T) ~ 135 over 5 years) past the true minimum, and the search chases noise.
3. **What works:** a 1-year cost function `cost(vy) = max |station - Earth|` has a sharp, clean minimum (it rises steeply on both sides because wrong speeds make the station swing away within months). A coarse grid scan over `vy/v_orb in [1.02, 1.06]` locates the basin, and golden-section refinement inside it converges to `vy = 1.0358 v_orb`. The station then stays between 0.014 and 0.029 AU of Earth for a full simulated 5 years (test-verified), tracing the kidney-shaped Lyapunov orbit that real Sun-Earth L1 missions like SOHO and DSCOVR actually fly.

The physics to take away: the numbers here are not "put the station at L1 with the right speed". There is no single right speed. The stable motion is a whole periodic orbit, and computing it is a boundary-value problem you solve by shooting.

### Retrograde vs prograde moon

Star + 5 M_Jup planet on a 1 AU circular orbit + a tiny moon at 0.65 of the planet's Hill radius `r_H = a (m_p/3 m_*)^(1/3)`. Dvorak (1986) found numerically that prograde moons are stable only inside ~0.49 r_H while retrograde moons survive out to ~0.93 r_H, because the Coriolis term in the rotating frame flips sign and stabilizes retrograde motion. At 0.65 r_H both conditions say: prograde unstable, retrograde stable.

The test integrates 12 years of each and confirms it: after 12 simulated years the retrograde moon is still bound at 0.063 AU from its planet while the prograde one has been ejected to 2.55 AU. This is one of the cleanest demonstrations of Hill stability you can watch, and it costs nothing but a checkbox flip in the preset list.

## Test suite (`cargo test --lib`)

16 tests, all passing:

| Test | What it proves | Measured |
|---|---|---|
| Energy conservation (Verlet) | Symplecticity: no secular drift | drift < 1e-8 over ~317 yr |
| Kepler's third law | Period matches `2 pi sqrt(a^3/GM)` | returns within 5e-3 AU after one period |
| Softening bounds acceleration | Close encounters don't explode | a < 1e6 at r = 1e-12 AU |
| Mercury 1PN precession | GR toggle reproduces the analytic rate | measured +2.5% vs 43"/century |
| Figure-eight boundedness | The choreography survives 8000 days | energy err < 1e-6, max r < 2.5 AU |
| L1 station | Lyapunov orbit stays put for 5 years | 0.014-0.029 AU from Earth |
| Moon stability split | Dvorak boundary is real physics | retro bound at 0.063 AU, pro ejected to 2.55 AU |
| Solar system sanity | Elements convert correctly, momentum zeroed | 9 bodies, \|P\| < 1e-12 |

## Numerical notes and known limits

- Fixed timestep, no adaptive stepping. Each preset ships a `dt` chosen for its fastest timescale (0.05 d solar system, 0.02 d Mercury/L1/moon cases, 0.2 d figure-eight). Substepping scales how many physics steps run per frame; it changes speed, never accuracy.
- 1PN is a post-Newtonian *approximation*, valid while `v/c << 1` and fields are weak. It adds precession correctly but does not model gravitational radiation, frame dragging on test bodies beyond the leading order, or strong-field dynamics. Toggling it off gives Newtonian gravity exactly.
- The camera renders positions as point sources with glow sprites sized by `focal * radius / distance`, clamped to a minimum pixel size, so the simulation is geometrically true but not photometrically realistic.
- Float64 throughout the physics; float32 only in GPU vertex data.
