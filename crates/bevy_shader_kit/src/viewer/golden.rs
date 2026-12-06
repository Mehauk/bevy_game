pub const CHANNEL_TOLERANCE: u8 = 4;
pub const MAX_RMSE: f64 = 0.015;
pub const MAX_OUTLIER_FRACTION: f64 = 0.005;
pub const DIFF_AMPLIFICATION: u16 = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiffStats {
    pub max_delta: u8,
    pub outlier_fraction: f64,
    pub rmse: f64,
}

impl DiffStats {
    pub fn passes(&self) -> bool {
        self.rmse <= MAX_RMSE && self.outlier_fraction <= MAX_OUTLIER_FRACTION
    }
}

pub fn compare(expected: &[u8], actual: &[u8]) -> Option<DiffStats> {
    if expected.len() != actual.len() || expected.len() % 4 != 0 {
        return None;
    }
    let pixels = expected.len() / 4;
    let mut squared_sum: f64 = 0.0;
    let mut outliers: u64 = 0;
    let mut max_delta: u8 = 0;
    for (expected, actual) in expected.chunks_exact(4).zip(actual.chunks_exact(4)) {
        for channel in 0..4 {
            let delta = expected[channel].abs_diff(actual[channel]);
            max_delta = max_delta.max(delta);
            if delta > CHANNEL_TOLERANCE {
                outliers += 1;
            }
            let normalized = delta as f64 / 255.0;
            squared_sum += normalized * normalized;
        }
    }
    Some(DiffStats {
        max_delta,
        outlier_fraction: outliers as f64 / (pixels * 4) as f64,
        rmse: (squared_sum / (pixels * 4) as f64).sqrt(),
    })
}

pub fn amplified_diff(expected: &[u8], actual: &[u8]) -> Option<Vec<u8>> {
    if expected.len() != actual.len() || expected.len() % 4 != 0 {
        return None;
    }
    Some(
        expected
            .iter()
            .zip(actual)
            .map(|(expected, actual)| {
                (expected.abs_diff(*actual) as u16 * DIFF_AMPLIFICATION).min(255) as u8
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(size: usize, rgba: [u8; 4]) -> Vec<u8> {
        rgba.to_vec().repeat(size * size)
    }

    fn with_spot(size: usize, rgba: [u8; 4], spot: usize, value: [u8; 4]) -> Vec<u8> {
        let mut buffer = solid(size, rgba);
        buffer[spot * 4..spot * 4 + 4].copy_from_slice(&value);
        buffer
    }

    #[test]
    fn identical_buffers_pass() {
        let image = solid(8, [10, 200, 30, 255]);
        let stats = compare(&image, &image).expect("same length compares");
        assert_eq!(stats.max_delta, 0);
        assert_eq!(stats.rmse, 0.0);
        assert!(stats.passes());
    }

    #[test]
    fn mismatched_lengths_are_rejected() {
        assert!(compare(&[0u8; 16], &[0u8; 12]).is_none());
        assert!(compare(&[0u8; 15], &[0u8; 15]).is_none());
        assert!(amplified_diff(&[0u8; 16], &[0u8; 12]).is_none());
    }

    #[test]
    fn one_lsb_noise_stays_inside_tolerance() {
        let expected = solid(16, [100, 150, 200, 255]);
        let actual: Vec<u8> = expected.iter().map(|v| v.saturating_add(1)).collect();
        let stats = compare(&expected, &actual).expect("compares");
        assert_eq!(stats.max_delta, 1);
        assert_eq!(stats.outlier_fraction, 0.0);
        assert!(stats.rmse < 0.015);
        assert!(stats.passes());
    }

    #[test]
    fn a_global_shift_fails_on_rmse() {
        let expected = solid(16, [100, 150, 200, 255]);
        let actual: Vec<u8> = expected
            .iter()
            .map(|v| v.saturating_add(CHANNEL_TOLERANCE + 1))
            .collect();
        let stats = compare(&expected, &actual).expect("compares");
        assert!(!stats.passes(), "a whole-image color shift must fail: {stats:?}");
    }

    #[test]
    fn a_localized_regression_fails_on_outliers() {
        let size = 32;
        let expected = solid(size, [70, 70, 70, 255]);
        let mut actual = expected.clone();
        let hot_pixels = size * size / 20;
        for pixel in 0..hot_pixels {
            actual[pixel * 4] = 250;
        }
        let stats = compare(&expected, &actual).expect("compares");
        assert!(stats.outlier_fraction > MAX_OUTLIER_FRACTION);
        assert!(!stats.passes());
    }

    #[test]
    fn a_single_hot_pixel_stays_within_the_outlier_budget() {
        let size = 64;
        let expected = solid(size, [70, 70, 70, 255]);
        let actual = with_spot(size, [70, 70, 70, 255], 1234, [250, 70, 70, 255]);
        let stats = compare(&expected, &actual).expect("compares");
        assert!(stats.passes(), "one pixel of drift is driver noise: {stats:?}");
    }

    #[test]
    fn the_diff_amplifies_changed_pixels_only() {
        let expected = solid(4, [10, 20, 30, 255]);
        let actual = with_spot(4, [10, 20, 30, 255], 5, [12, 20, 30, 255]);
        let diff = amplified_diff(&expected, &actual).expect("diffs");
        assert_eq!(diff.len(), expected.len());
        assert_eq!(diff[5 * 4], 16);
        assert_eq!(diff[5 * 4 + 1], 0);
        assert!(
            diff.iter()
                .enumerate()
                .all(|(i, value)| *value == 0 || i == 5 * 4),
            "only the changed channel may light up"
        );
    }

    #[test]
    fn the_diff_saturates_instead_of_wrapping() {
        let expected = vec![0u8; 8];
        let actual = vec![255u8; 8];
        let diff = amplified_diff(&expected, &actual).expect("diffs");
        assert!(diff.iter().all(|v| *v == 255));
    }
}
