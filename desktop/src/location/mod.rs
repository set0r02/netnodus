/// Geographic position of a paired device (e.g., phone).
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceLocation {
    pub device_id: String,
    pub online: bool,
    pub lat: f64,
    pub lng: f64,
    pub accuracy: f64,
    pub battery: i32,
    pub updated_at: String,
}

/// Computes great-circle distance in meters between two WGS84 coordinates (Haversine formula).
pub fn distance_meters(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lng = (lng2 - lng1).to_radians();
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lng / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    EARTH_RADIUS_M * c
}

/// Formats distance in meters into a readable string ("350 m" or "4.20 km").
pub fn format_distance(meters: f64) -> String {
    if meters < 1000.0 {
        format!("{:.0} m", meters)
    } else {
        format!("{:.2} km", meters / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_moscow_to_spb_distance() {
        let km = distance_meters(55.7558, 37.6173, 59.9343, 30.3351) / 1000.0;
        assert!(km > 620.0 && km < 650.0, "expected ~634 km, got {km}");
    }

    #[test]
    fn formats_distance_units() {
        assert_eq!(format_distance(245.4), "245 m");
        assert_eq!(format_distance(3450.0), "3.45 km");
    }
}
