//! Preset initial conditions. Every preset is built from published physics:
//! JPL J2000 Keplerian elements for the solar system, the Chenciner-Moore
//! choreography for the figure eight, analytic L1 for the station case.
//! See PHYSICS.md section "Presets" for how each set is derived.

use crate::elements::{self, Elements};
use crate::physics::{Body, System, Vec3, G};

pub const PRESETS: &[&str] = &[
    "Solar system (J2000)",
    "Figure-eight three-body",
    "Binary star + circumbinary planet",
    "Sun-Earth L1 station",
    "Retrograde moon (stable)",
    "Prograde moon (ejects)",
];

// JPL approximate Keplerian elements at J2000 (a AU, e, i deg, Omega deg,
// w=varpi-Omega deg, M=L-varpi deg), from "Keplerian Elements for Approximate
// Ephemerides of the Major Planets" (Standish). Masses in solar masses.
const PLANETS: &[(&str, f64, [f64; 6], [f32; 3])] = &[
    ("Mercury", 1.660_08e-7, [0.387_099_27, 0.205_635_93, 7.004_979_02, 48.330_765_93, 29.127_030_35, 174.792_527_22], [0.72, 0.70, 0.66]),
    ("Venus",   2.447_71e-6, [0.723_335_66, 0.006_776_72, 3.394_711_77, 76.679_847_66, 54.922_647_84, 50.376_604_00], [0.95, 0.80, 0.45]),
    ("Earth",   3.003_49e-6, [1.000_002_56, 0.016_708_63, -0.000_015_31, 349.958_2, 102.937_681_93, -52.464_001_32], [0.35, 0.55, 0.90]),
    ("Mars",    3.227_15e-7, [1.523_710_34, 0.093_403_01, 1.849_691_42, 49.559_538_91, -23.017_135_33, 19.151_842_76], [0.80, 0.30, 0.15]),
    ("Jupiter", 9.545_08e-4, [5.202_887_00, 0.048_497_94, 1.303_725_35, 102.868_301_01, -88.139_821_18, 19.667_961_61], [0.85, 0.75, 0.55]),
    ("Saturn",  2.856_22e-4, [9.536_675_94, 0.055_509_29, 2.485_991_87, 113.715_877_55, -25.500_000_00, 31.744_306_09], [0.92, 0.84, 0.68]),
    ("Uranus",  4.365_73e-5, [19.189_164_84, 0.047_156_86, 0.773_196_40, 168.732_857_20, 12.231_390_59, 142.257_852_51], [0.55, 0.80, 0.92]),
    ("Neptune", 5.150_92e-5, [30.069_922_74, 0.008_585_87, 1.771_967_95, 48.786_769_43, -0.032_067_00, 100.105_626_45], [0.25, 0.35, 0.85]),
];

fn body(name: &str, m: f64, p: Vec3, v: Vec3, color: [f32; 3]) -> Body {
    Body { name: name.into(), m, p, v, color }
}

pub fn solar_system() -> System {
    let mu = G; // heliocentric two-body parameter with M_sun = 1
    let mut bodies = vec![body("Sun", 1.0, Vec3::ZERO, Vec3::ZERO, [1.0, 0.85, 0.4])];
    for (name, m, el, color) in PLANETS {
        let e = Elements {
            a: el[0],
            e: el[1],
            i_deg: el[2],
            omega_deg: el[3],
            w_deg: el[4],
            m0_deg: el[5],
        };
        let (p, v) = elements::heliocentric_state(&e, mu);
        bodies.push(body(name, *m, p, v, *color));
    }
    let mut sys = System::new(bodies);
    sys.zero_momentum(); // barycentric frame: no drifting origin
    sys.softening = 1e-4;
    sys.dt = 0.05;
    sys
}

/// Chenciner-Moore figure-eight choreography (Sim6 1993). In dimensionless
/// units G = m = 1:
///   p1 = (0.9700043, -0.24308753), p2 = -p1, p3 = 0
///   v1 = v2 = (0.466203724, 0.432985899), v3 = -2 v1
/// Total energy -1.436722334... Scaled to AU / solar masses / days with a
/// length scale L and body mass m: v_scale = sqrt(G m / L), t_scale = L/v_scale.
pub fn figure_eight() -> System {
    let m = 0.02; // each body, solar masses
    let l = 1.0; // AU
    let vs = (G * m / l).sqrt();
    let x1 = 0.970_004_3;
    let y1 = -0.243_087_53;
    let v1x = 0.466_203_724;
    let v1y = 0.432_985_899;
    let p1 = Vec3::new(x1, y1, 0.0);
    let p2 = Vec3::new(-x1, -y1, 0.0);
    let v1 = Vec3::new(v1x, v1y, 0.0) * vs;
    let v3 = v1 * -2.0;
    let mut sys = System::new(vec![
        body("A", m, p1 * l, v1, [1.0, 0.95, 0.75]),
        body("B", m, p2 * l, v1, [0.65, 0.8, 1.0]),
        body("C", m, Vec3::ZERO, v3, [1.0, 0.55, 0.45]),
    ]);
    sys.softening = 1e-6;
    sys.dt = 0.2; // ~13k steps per choreography period
    sys
}

/// Two stars in a tight circular binary, one planet on a wide (P-type) orbit
/// slightly inclined to the binary plane. Kepler-16-style architecture scaled up.
pub fn binary_planet() -> System {
    let m1 = 1.0;
    let m2 = 0.5;
    let a_b = 1.0; // binary separation AU
    let mu_t = G * (m1 + m2);
    // circular two-body: each star orbits the barycenter
    let r1 = a_b * m2 / (m1 + m2);
    let r2 = a_b * m1 / (m1 + m2);
    let v = (mu_t / a_b).sqrt(); // relative speed; scale per star
    let v1 = v * m2 / (m1 + m2);
    let v2 = v * m1 / (m1 + m2);
    // planet on a 5 AU circular orbit, 8 deg inclined, prograde
    let a_p = 5.0;
    let incl = 8f64.to_radians();
    let vp = elements::circular_speed(mu_t, a_p);
    let p_p = Vec3::new(a_p, 0.0, 0.0);
    let v_p = Vec3::new(0.0, vp * incl.cos(), vp * incl.sin());
    let mut sys = System::new(vec![
        body("Star A", m1, Vec3::new(-r1, 0.0, 0.0), Vec3::new(0.0, v1, 0.0), [1.0, 0.82, 0.45]),
        body("Star B", m2, Vec3::new(r2, 0.0, 0.0), Vec3::new(0.0, -v2, 0.0), [1.0, 0.6, 0.35]),
        body("Planet", 1e-3, p_p, v_p, [0.4, 0.75, 0.8]),
    ]);
    sys.zero_momentum();
    sys.softening = 1e-4;
    sys.dt = 0.02;
    sys
}

/// Restricted three-body L1: a massless station on a planar Lyapunov orbit
/// around L1 between Sun and an Earth-mass planet.
/// Sitting exactly ON L1 is unstable (a saddle point), so instead we find the
/// periodic orbit by shooting: start on the Sun-Earth line at distance A from
/// L1 with a guessed co-orbital speed, integrate half a period, and Newton-iterate
/// the guess until the orbit crosses the line perpendicularly again.
pub fn l1_station() -> System {
    let m_sun = 1.0;
    let m_earth = 3.003_49e-6;
    let a = 1.0; // separation AU
    let mu: f64 = m_earth / (m_sun + m_earth);

    // Barycentric circular two-body configuration.
    let omega = (G * (m_sun + m_earth) / (a * a * a)).sqrt();
    let p1 = Vec3::new(-mu * a, 0.0, 0.0);
    let p2 = Vec3::new((1.0 - mu) * a, 0.0, 0.0);
    let v1 = Vec3::new(0.0, -omega * mu * a, 0.0);
    let v2 = Vec3::new(0.0, omega * (1.0 - mu) * a, 0.0);

    // Collinear equilibrium in the rotating frame, units a = 1, M_total = 1:
    //   f(x) = x - (1-mu)/x^2 + mu/(1-x)^2 = 0   for L1 with 0 < x < 1.
    // Newton iteration from the leading-order guess x = 1 - (mu/3)^(1/3).
    let mut x: f64 = 1.0 - (mu / 3.0).cbrt();
    for _ in 0..20 {
        let f = x - (1.0 - mu) / (x * x) + mu / ((1.0 - x) * (1.0 - x));
        let df = 1.0 + 2.0 * (1.0 - mu) / (x * x * x) + 2.0 * mu / ((1.0 - x).powi(3));
        x -= f / df;
    }
    let x_l1 = p1.x + x * a; // L1 in the barycentric inertial frame

    // The exact L1 point is a saddle: any tiny unstable component grows at
    // ~1/year (e-folding ~ a year), so the station must sit on the orbit with
    // the unstable manifold cancelled. Root-finding on "perpendicular return"
    // fails because near-Keplerian orbits return perpendicularly for almost
    // any vy - the criterion is degenerate. Instead, search vy directly for
    // the value that keeps the station-Earth distance bounded: cost(vy) = max
    // distance over one year has a sharp minimum at the stable orbit.
    let dt = 0.01;
    let amplitude = 0.004; // AU offset from L1 along the Sun-Earth line
    let p0 = Vec3::new(x_l1 - amplitude, 0.0, 0.0);
    let v_orb = omega * p0.x;

    let cost = |vy: f64| -> f64 {
        let mut sys = System::new(vec![
            body("Sun", m_sun, p1, v1, [1.; 3]),
            body("Earth", m_earth, p2, v2, [1.; 3]),
            body("S", 1e-12, p0, Vec3::new(0.0, vy, 0.0), [1.; 3]),
        ]);
        sys.softening = 1e-6;
        let mut dmax = 0.0f64;
        // One-year horizon, not five: exponential sensitivity over longer arcs
        // amplifies float noise (e^lambda*T ~ 135 at 5 yr) past the true
        // minimum, so the search chases round-off instead of physics.
        for _ in 0..(365.25 / dt) as usize {
            sys.step(dt);
            let e = sys.bodies[1].p;
            dmax = dmax.max((sys.bodies[2].p - e).norm());
        }
        dmax
    };

    // Coarse scan for the basin, then golden-section refinement inside it.
    let mut best_vy = v_orb;
    let mut best_f = f64::INFINITY;
    let mut grid: Vec<f64> = Vec::new();
    for k in 0..=40 {
        let vy = v_orb * (1.02 + 0.001 * k as f64);
        let f = cost(vy);
        grid.push(vy);
        if f < best_f {
            best_f = f;
            best_vy = vy;
        }
    }
    let idx = grid.iter().position(|&v| v == best_vy).unwrap();
    let mut a = grid[idx.saturating_sub(1)];
    let mut b = grid[std::cmp::min(idx + 1, grid.len() - 1)];
    let phi = (5.0f64).sqrt() / 2.0 - 1.0; // golden ratio conjugate
    let mut c = b - phi * (b - a);
    let mut d = a + phi * (b - a);
    let (mut fc, mut fd) = (cost(c), cost(d));
    for _ in 0..60 {
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - phi * (b - a);
            fc = cost(c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + phi * (b - a);
            fd = cost(d);
        }
    }
    let vy_final = 0.5 * (a + b);

    let mut sys = System::new(vec![
        body("Sun", m_sun, p1, v1, [1.0, 0.85, 0.4]),
        body("Earth", m_earth, p2, v2, [0.35, 0.55, 0.9]),
        body(
            "Station (Lyapunov orbit)",
            1e-12,
            p0,
            Vec3::new(0.0, vy_final, 0.0),
            [1.0, 1.0, 1.0],
        ),
    ]);
    sys.softening = 1e-6;
    sys.dt = dt;
    sys
}

/// Star + planet + moon at 0.65 of the planet's Hill radius.
/// Dvorak (1986): prograde orbits are stable only inside ~0.49 Hill radii,
/// retrograde up to ~0.93. So this setup ejects the prograde moon within a few
/// planetary years while the retrograde one survives - visible physics.
fn moon_preset(retrograde: bool) -> System {
    let m_star = 1.0;
    let m_planet = 5e-3; // ~5 Jupiter masses for a wide Hill sphere
    let m_moon = 3e-6;
    let a_p = 1.0; // planet orbit AU
    let mu_p = G * (m_star + m_planet);
    let v_p = elements::circular_speed(mu_p, a_p);
    let r_hill = a_p * (m_planet / (3.0 * m_star)).powf(1.0 / 3.0);
    let r_m = 0.65 * r_hill; // right on the stability boundary
    let v_m_rel = (G * m_planet / r_m).sqrt();
    let sign = if retrograde { -1.0 } else { 1.0 };
    let mut sys = System::new(vec![
        body("Star", m_star, Vec3::ZERO, Vec3::ZERO, [1.0, 0.85, 0.4]),
        body(
            "Planet",
            m_planet,
            Vec3::new(a_p, 0.0, 0.0),
            Vec3::new(0.0, v_p, 0.0),
            [0.85, 0.72, 0.5],
        ),
        body(
            if retrograde { "Moon (retro)" } else { "Moon (pro)" },
            m_moon,
            Vec3::new(a_p + r_m, 0.0, 0.0),
            Vec3::new(0.0, v_p + sign * v_m_rel, 0.0),
            [0.75, 0.8, 0.9],
        ),
    ]);
    sys.softening = 1e-6;
    sys.dt = 0.02;
    sys
}

pub fn by_name(name: &str) -> System {
    match name {
        "Figure-eight three-body" => figure_eight(),
        "Binary star + circumbinary planet" => binary_planet(),
        "Sun-Earth L1 station" => l1_station(),
        "Retrograde moon (stable)" => moon_preset(true),
        "Prograde moon (ejects)" => moon_preset(false),
        _ => solar_system(),
    }
}

pub fn default_name() -> &'static str {
    PRESETS[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::C_AU_PER_DAY;
    use std::f64::consts::PI;

    #[test]
    fn solar_system_planets_are_on_helio_centric_orbits() {
        let sys = solar_system();
        assert_eq!(sys.bodies.len(), 9);
        for b in &sys.bodies[1..] {
            assert!(b.v.norm().is_finite() && b.v.norm() < 0.1); // AU/day: Earth ~0.063
        }
        // total momentum ~zero after zero_momentum
        let p: Vec3 = sys.bodies.iter().fold(Vec3::ZERO, |s, b| s + b.v * b.m);
        assert!(p.norm() < 1e-12);
    }

    #[test]
    fn figure_eight_conserves_energy_and_stays_bounded() {
        let mut sys = figure_eight();
        let e0 = sys.energy();
        for _ in 0..40_000 {
            sys.step(sys.dt); // ~8000 days, a few periods
        }
        let de = ((sys.energy() - e0) / e0).abs();
        // Bounded oscillation of a symplectic integrator on a chaotic-ish orbit.
        assert!(de < 1e-6, "energy error {} exceeds 1e-6", de);
        let maxr = sys.bodies.iter().map(|b| b.p.norm()).fold(0.0, f64::max);
        assert!(maxr < 2.5, "choreography escaped: max radius {}", maxr);
    }

    #[test]
    fn mercury_1pn_precession_matches_gr_prediction() {
        // Sun + Mercury only, so the precession is pure GR (no planetary perturbations).
        let el = Elements {
            a: 0.387_099_27,
            e: 0.205_635_93,
            i_deg: 7.004_979_02,
            omega_deg: 48.330_765_93,
            w_deg: 29.127_030_35,
            m0_deg: 174.792_527_22,
        };
        let (p, v) = elements::heliocentric_state(&el, G);
        let build = |pn: bool| {
            let mut s = System::new(vec![
                body("Sun", 1.0, Vec3::ZERO, Vec3::ZERO, [1.; 3]),
                body("Mercury", 1.66e-7, p, v, [1.; 3]),
            ]);
            s.pn = pn;
            s.softening = 1e-9;
            s
        };
        let dt = 0.02; // days; Mercury period is ~88 d -> 4400 steps/orbit
        let years = 200.0;
        let steps = (years * 365.25 / dt) as usize;

        let run = |pn: bool| -> f64 {
            let mut sys = build(pn);
            let mut prev_r = f64::MAX;
            let mut rising = false;
            let mut last_angle: Option<f64> = None;
            let mut total = 0.0f64;
            let mut orbits = 0u32;
            for i in 0..steps {
                sys.step(dt);
                if i % 40 != 0 {
                    continue; // sample periapsis every ~0.8 d
                }
                let b = &sys.bodies[1];
                let r = b.p.norm();
                if rising && r > prev_r {
                    let ang = b.p.y.atan2(b.p.x);
                    if let Some(a0) = last_angle {
                        let mut d = ang - a0;
                        while d <= -PI {
                            d += 2.0 * PI;
                        }
                        while d > PI {
                            d -= 2.0 * PI;
                        }
                        total += d;
                        orbits += 1;
                    }
                    last_angle = Some(ang);
                    rising = false;
                } else if !rising && r < prev_r {
                    rising = true;
                }
                prev_r = r;
            }
            let _ = orbits;
            total / (years * 365.25) // rad per day
        };

        let with_pn = run(true);
        let without_pn = run(false);
        // analytic: domega/dt = 6 pi G M / (c^2 a (1-e^2)) / T_perihelion, per orbit
        let a = el.a;
        let e = el.e;
        let t_orb = 2.0 * PI * (a.powi(3) / G).sqrt();
        let analytic = 6.0 * PI * G / (C_AU_PER_DAY * C_AU_PER_DAY * a * (1.0 - e * e)) / t_orb;
        let measured = with_pn - without_pn; // subtract any numerical drift
        println!("analytic {} rad/day, measured {} rad/day", analytic, measured);
        assert!(
            (measured - analytic).abs() / analytic < 0.15,
            "precession off: analytic {}, measured {}",
            analytic,
            measured
        );
    }

    #[test]
    fn l1_station_stays_on_lyapunov_orbit() {
        let mut sys = l1_station();
        let (mut dmin, mut dmax) = (f64::MAX, 0.0f64);
        for _ in 0..(5.0 * 365.25 / sys.dt) as usize {
            sys.step(sys.dt); // five years
            let d = (sys.bodies[2].p - sys.bodies[1].p).norm();
            dmin = dmin.min(d);
            dmax = dmax.max(d);
        }
        println!("station-Earth distance range: {} .. {} AU", dmin, dmax);
        assert!(dmax < 0.15, "station escaped L1 region: max {}", dmax);
        assert!(dmin > 0.001, "station collided with Earth: min {}", dmin);
    }

    #[test]
    fn retrograde_moon_survives_prograde_ejects() {
        let days = 12.0 * 365.25;
        let max_dist = |retro: bool| -> f64 {
            let mut sys = moon_preset(retro);
            for _ in 0..(days / sys.dt) as usize {
                sys.step(sys.dt);
            }
            let planet = &sys.bodies[1];
            (sys.bodies[2].p - planet.p).norm()
        };
        let r_retro = max_dist(true);
        let r_pro = max_dist(false);
        println!("after 12y: retro moon at {} AU, prograde at {} AU from planet", r_retro, r_pro);
        assert!(r_retro < 0.25, "retrograde moon escaped: {}", r_retro);
        assert!(r_pro > 1.0, "prograde moon did NOT escape: {}", r_pro);
    }
}
