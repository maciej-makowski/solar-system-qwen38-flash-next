//! Keplerian orbital elements -> heliocentric Cartesian state vectors.
//! Standard rotation sequence Rz(Omega) * Rx(i) * Rz(omega) applied to the
//! perifocal frame. Epoch is J2000 for the planet table in presets.rs.

use crate::physics::{Vec3, G};

#[derive(Clone, Copy, Debug)]
pub struct Elements {
    pub a: f64, // semi-major axis, AU
    pub e: f64, // eccentricity
    pub i_deg: f64, // inclination, deg
    pub omega_deg: f64, // longitude of ascending node Omega, deg
    pub w_deg: f64, // argument of perihelion, deg
    pub m0_deg: f64, // mean anomaly at epoch, deg
}

/// Solve Kepler's equation M = E - e sin E by Newton iteration.
pub fn solve_kepler(m: f64, e: f64) -> f64 {
    let mut e_anom = if e < 0.8 { m } else { std::f64::consts::PI };
    for _ in 0..60 {
        let f = e_anom - e * e_anom.sin() - m;
        let fp = 1.0 - e * e_anom.cos();
        let d = f / fp;
        e_anom -= d;
        if d.abs() < 1e-14 {
            break;
        }
    }
    e_anom
}

/// Heliocentric position (AU) and velocity (AU/day) for the given elements.
/// `mu` = G * M_central in AU^3/day^2.
pub fn heliocentric_state(el: &Elements, mu: f64) -> (Vec3, Vec3) {
    let (a, e) = (el.a, el.e);
    let m = el.m0_deg.to_radians();
    let e_anom = solve_kepler(m, e);

    // True anomaly and radius in the perifocal frame.
    let nu = 2.0 * ((1.0 + e).sqrt() * (e_anom / 2.0).sin()).atan2(
        (1.0 - e).sqrt() * (e_anom / 2.0).cos(),
    );
    let r = a * (1.0 - e * e_anom.cos());
    let p = a * (1.0 - e * e); // semi-latus rectum
    let vp = (mu / p).sqrt();

    let pos_pf = Vec3::new(r * nu.cos(), r * nu.sin(), 0.0);
    let vel_pf = Vec3::new(-vp * nu.sin(), vp * (e + nu.cos()), 0.0);

    // Perifocal -> ecliptic: apply Rz(omega), then Rx(i), then Rz(Omega).
    let (cw, sw) = el.w_deg.to_radians().sin_cos();
    let (ci, si) = el.i_deg.to_radians().sin_cos();
    let (co, so) = el.omega_deg.to_radians().sin_cos();

    fn rot_z(v: Vec3, c: f64, s: f64) -> Vec3 {
        Vec3::new(c * v.x - s * v.y, s * v.x + c * v.y, v.z)
    }
    fn rot_x(v: Vec3, c: f64, s: f64) -> Vec3 {
        Vec3::new(v.x, c * v.y - s * v.z, s * v.y + c * v.z)
    }

    let rot = |v: Vec3| -> Vec3 {
        let v = rot_z(v, cw, sw);
        let v = rot_x(v, ci, si);
        rot_z(v, co, so)
    };
    (rot(pos_pf), rot(vel_pf))
}

/// Mean motion in rad/day for a circular orbit of radius r around mass m.
pub fn circular_speed(mu_total: f64, r: f64) -> f64 {
    (mu_total / r).sqrt()
}

/// Gravitational parameter mu = G * M for a mass in solar masses.
pub fn mu_msun(m: f64) -> f64 {
    G * m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circular_orbit_radius_is_constant() {
        let el = Elements { a: 1.0, e: 0.0, i_deg: 0.0, omega_deg: 0.0, w_deg: 0.0, m0_deg: 0.0 };
        let (p, v) = heliocentric_state(&el, G);
        assert!((p.norm() - 1.0).abs() < 1e-9);
        // circular speed for mu=G: sqrt(G/1)
        assert!((v.norm() - G.sqrt()).abs() < 1e-9);
        // velocity perpendicular to position
        assert!(p.dot(v).abs() < 1e-12);
    }

    #[test]
    fn inclined_orbit_is_planar() {
        let el = Elements { a: 2.0, e: 0.4, i_deg: 35.0, omega_deg: 60.0, w_deg: 120.0, m0_deg: 15.0 };
        let (p1, v1) = heliocentric_state(&el, G);
        let h = p1.cross(v1); // orbit normal
        // advance ~a quarter orbit by brute force with the integrator
        let mut sys = crate::physics::System::new(vec![
            crate::physics::Body { name: "s".into(), m: 1.0, p: Vec3::ZERO, v: Vec3::ZERO, color: [1.; 3] },
            crate::physics::Body { name: "p".into(), m: 1e-9, p: p1, v: v1, color: [1.; 3] },
        ]);
        sys.softening = 1e-9;
        for _ in 0..50_000 {
            sys.step(0.01);
        }
        let p2 = sys.bodies[1].p;
        // p2 must lie in the plane with normal h
        assert!((h.dot(p2 - Vec3::ZERO)).abs() / h.norm() < 1e-6);
    }

    #[test]
    fn kepler_solver_matches_for_high_e() {
        let e = 0.9;
        let m = 0.7;
        let ea = solve_kepler(m, e);
        assert!((ea - e * ea.sin() - m).abs() < 1e-12);
    }
}
