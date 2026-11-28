//! N-body gravity in 3D with optional 1PN (first post-Newtonian) correction.
//! Units: length AU, time days, mass solar masses. See PHYSICS.md for the full derivation.

use std::ops::{Add, Sub};

/// Gaussian gravitational constant squared: G in AU^3 / (M_sun * day^2).
pub const G: f64 = 2.959_122_082_855_911_5e-4;

/// Speed of light in AU/day (299792.458 km/s, 1 AU = 1.495978707e8 km).
pub const C_AU_PER_DAY: f64 = 299_792.458 * 86_400.0 / 1.495_978_707e8;

#[derive(Clone, Copy, Debug)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    pub fn dot(&self, o: Vec3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn norm2(&self) -> f64 {
        self.dot(*self)
    }
    pub fn norm(&self) -> f64 {
        self.norm2().sqrt()
    }
    pub fn cross(&self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl std::ops::Mul<f64> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f64) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

#[derive(Clone, Debug)]
pub struct Body {
    pub name: String,
    pub m: f64, // solar masses
    pub p: Vec3, // AU
    pub v: Vec3, // AU/day
    pub color: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct System {
    pub bodies: Vec<Body>,
    /// Plummer softening in AU: replaces r -> sqrt(r^2 + eps^2) to tame close encounters.
    pub softening: f64,
    /// Enable 1PN relativistic correction.
    pub pn: bool,
    /// Simulated time in days since epoch.
    pub time: f64,
    /// Fixed physics step for this preset, in days.
    pub dt: f64,
}

impl System {
    pub fn new(bodies: Vec<Body>) -> Self {
        Self { bodies, softening: 1e-3, pn: false, time: 0.0, dt: 0.05 }
    }

    /// Pairwise acceleration. Newtonian term plus, when `pn` is set, the
    /// Einstein-Infeld-Hoffmann leading relativistic correction (see PHYSICS.md).
    pub fn accel(&self) -> Vec<Vec3> {
        let n = self.bodies.len();
        let mut a = vec![Vec3::ZERO; n];
        let e2 = self.softening * self.softening;
        let inv_c2 = if self.pn { 1.0 / (C_AU_PER_DAY * C_AU_PER_DAY) } else { 0.0 };

        for i in 0..n {
            let bi = &self.bodies[i];
            for j in (i + 1)..n {
                let bj = &self.bodies[j];
                let dr = bj.p - bi.p;
                let r2 = dr.norm2() + e2;
                let r = r2.sqrt();
                let rvj = dr.dot(bj.v);
                // 1PN bracket (EIH, pairwise form of Rein & Liu 2012).
                // Zero when pn=false, so the Newtonian path costs nothing extra.
                let corr = inv_c2 * (4.0 * G * (bi.m + bj.m) / r
                    - bi.v.norm2()
                    - 2.0 * bj.v.norm2()
                    + 4.0 * bi.v.dot(bj.v)
                    + 1.5 * rvj * rvj / r2);
                let f = G / (r2 * r) * (1.0 + corr);
                a[i] = a[i] + dr * (bj.m * f);
                a[j] = a[j] - dr * (bi.m * f);
            }
        }
        a
    }

    /// One velocity-Verlet (leapfrog) step. Symplectic: energy oscillates but does not drift.
    pub fn step(&mut self, dt: f64) {
        let n = self.bodies.len();
        let a0 = self.accel();
        for i in 0..n {
            self.bodies[i].v = self.bodies[i].v + a0[i] * (dt * 0.5);
            self.bodies[i].p = self.bodies[i].p + self.bodies[i].v * dt;
        }
        let a1 = self.accel();
        for i in 0..n {
            self.bodies[i].v = self.bodies[i].v + a1[i] * (dt * 0.5);
        }
        self.time += dt;
    }

    /// Total Newtonian energy (KE + PE with softening), for monitoring integrator drift.
    pub fn energy(&self) -> f64 {
        let mut e = 0.0;
        let e2 = self.softening * self.softening;
        for i in 0..self.bodies.len() {
            let bi = &self.bodies[i];
            e += 0.5 * bi.m * bi.v.norm2();
            for j in (i + 1)..self.bodies.len() {
                let bj = &self.bodies[j];
                let r = (bj.p - bi.p).norm2() + e2;
                e -= G * bi.m * bj.m / r.sqrt();
            }
        }
        e
    }

    pub fn center_of_mass(&self) -> Vec3 {
        let mut m_tot = 0.0;
        let mut c = Vec3::ZERO;
        for b in &self.bodies {
            m_tot += b.m;
            c = c + b.p * b.m;
        }
        if m_tot > 0.0 { c * (1.0 / m_tot) } else { c }
    }

    /// Shift positions to the center of mass and cancel total momentum,
    /// so the system cannot drift across the sky.
    pub fn zero_momentum(&mut self) {
        let c = self.center_of_mass();
        let mut p_tot = Vec3::ZERO;
        let m_tot: f64 = self.bodies.iter().map(|b| b.m).sum();
        for b in &self.bodies {
            p_tot = p_tot + b.v * b.m;
        }
        let v_cm = p_tot * (1.0 / m_tot);
        for i in 0..self.bodies.len() {
            self.bodies[i].p = self.bodies[i].p - c;
            self.bodies[i].v = self.bodies[i].v - v_cm;
        }
    }

    /// Largest body radius used for camera framing, in AU.
    pub fn max_radius(&self) -> f64 {
        self.bodies.iter().map(|b| b.p.norm()).fold(0.0, f64::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(name: &str, m: f64, p: Vec3, v: Vec3) -> Body {
        Body { name: name.into(), m, p, v, color: [1.0, 1.0, 1.0] }
    }

    #[test]
    fn verlet_conserves_energy_on_an_orbit() {
        let mu = G; // sun mass = 1
        let (a, e) = (1.0, 0.2);
        let rp = a * (1.0 - e);
        let vp = (mu * (2.0 / rp - 1.0 / a)).sqrt();
        let mut sys = System::new(vec![
            body("sun", 1.0, Vec3::ZERO, Vec3::ZERO),
            body("planet", 1e-6, Vec3::new(rp, 0.0, 0.0), Vec3::new(0.0, vp, 0.0)),
        ]);
        sys.softening = 1e-9;
        let e0 = sys.energy();
        for _ in 0..20_000 {
            sys.step(0.005); // ~317 days, nearly one period
        }
        let drift = ((sys.energy() - e0) / e0).abs();
        // Symplectic integrators oscillate in energy at O(dt^2); they do not drift.
        assert!(drift < 1e-8, "energy error {} exceeds 1e-8", drift);
    }

    #[test]
    fn kepler_third_law_period() {
        let mu = G;
        let (a, e) = (1.0, 0.2);
        let rp = a * (1.0 - e);
        let vp = (mu * (2.0 / rp - 1.0 / a)).sqrt();
        let mut sys = System::new(vec![
            body("sun", 1.0, Vec3::ZERO, Vec3::ZERO),
            body("planet", 1e-9, Vec3::new(rp, 0.0, 0.0), Vec3::new(0.0, vp, 0.0)),
        ]);
        sys.softening = 1e-9;
        let t_period = std::f64::consts::TAU * (a * a * a / mu).sqrt(); // Kepler III
        let dt = 0.005;
        let steps = (t_period / dt).round() as usize;
        for _ in 0..steps {
            sys.step(dt);
        }
        let back = (sys.bodies[1].p - Vec3::new(rp, 0.0, 0.0)).norm();
        assert!(back < 5e-3, "after one Kepler period planet is {} AU from start", back);
    }

    #[test]
    fn softening_bounds_acceleration() {
        let mut sys = System::new(vec![
            body("a", 1.0, Vec3::ZERO, Vec3::ZERO),
            body("b", 1.0, Vec3::new(1e-12, 0.0, 0.0), Vec3::ZERO),
        ]);
        sys.softening = 1e-3;
        let a = sys.accel();
        assert!(a[0].norm() < 1e6); // without softening this would be ~1e24
    }
}
