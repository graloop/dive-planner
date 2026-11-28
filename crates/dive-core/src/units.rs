//! Unit conversions. The engine works in metres, bar and litres.

pub const BAR_PER_PSI: f64 = 0.068_947_572_93;
pub const PSI_PER_BAR: f64 = 1.0 / BAR_PER_PSI;
pub const LITRES_PER_CUBIC_FOOT: f64 = 28.316_846_592;
pub const METRES_PER_FOOT: f64 = 0.3048;

pub fn psi_to_bar(psi: f64) -> f64 {
    psi * BAR_PER_PSI
}
pub fn bar_to_psi(bar: f64) -> f64 {
    bar * PSI_PER_BAR
}
pub fn cuft_to_litres(cuft: f64) -> f64 {
    cuft * LITRES_PER_CUBIC_FOOT
}
pub fn litres_to_cuft(litres: f64) -> f64 {
    litres / LITRES_PER_CUBIC_FOOT
}
pub fn feet_to_metres(ft: f64) -> f64 {
    ft * METRES_PER_FOOT
}
pub fn metres_to_feet(m: f64) -> f64 {
    m / METRES_PER_FOOT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        assert!((bar_to_psi(psi_to_bar(3000.0)) - 3000.0).abs() < 1e-9);
        assert!((litres_to_cuft(cuft_to_litres(80.0)) - 80.0).abs() < 1e-9);
        assert!((metres_to_feet(30.0) - 98.425).abs() < 1e-3);
        assert!((bar_to_psi(200.0) - 2900.75).abs() < 0.01);
    }
}
