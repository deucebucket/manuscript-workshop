//! CSS colours as overlay styles use them (the strict grammar `ws-core` validates) to RGBA.

/// RGBA of a colour accepted by the overlay style grammar, else `None`.
pub fn parse_css_colour(c: &str) -> Option<[u8; 4]> {
    let c = c.trim();
    if let Some(hex) = c.strip_prefix('#') {
        let d: Vec<u8> = hex.bytes().map(|b| (b as char).to_digit(16).map(|v| v as u8)).collect::<Option<_>>()?;
        return match d.len() {
            3 => Some([d[0] * 17, d[1] * 17, d[2] * 17, 255]),
            4 => Some([d[0] * 17, d[1] * 17, d[2] * 17, d[3] * 17]),
            6 => Some([d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5], 255]),
            8 => Some([d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5], d[6] * 16 + d[7]]),
            _ => None,
        };
    }
    let lower = c.to_ascii_lowercase();
    let named = match lower.as_str() {
        "black" => Some([0, 0, 0]),
        "white" => Some([255, 255, 255]),
        "red" => Some([255, 0, 0]),
        "green" => Some([0, 128, 0]),
        "blue" => Some([0, 0, 255]),
        "magenta" => Some([255, 0, 255]),
        "cyan" => Some([0, 255, 255]),
        "yellow" => Some([255, 255, 0]),
        "orange" => Some([255, 165, 0]),
        "purple" => Some([128, 0, 128]),
        "gray" | "grey" => Some([128, 128, 128]),
        "brown" => Some([165, 42, 42]),
        "pink" => Some([255, 192, 203]),
        _ => None,
    };
    if let Some([r, g, b]) = named {
        return Some([r, g, b, 255]);
    }
    let (func, rest) = lower.split_once('(')?;
    let args = rest.strip_suffix(')')?;
    let nums: Vec<&str> = args.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
    let num = |s: &str, scale: f64| -> Option<f64> {
        if let Some(p) = s.strip_suffix('%') {
            p.parse::<f64>().ok().map(|v| v / 100.0 * scale)
        } else {
            s.parse::<f64>().ok()
        }
    };
    let alpha = |i: usize| -> Option<u8> {
        match nums.get(i) {
            None => Some(255),
            Some(s) => {
                let v = if s.ends_with('%') { num(s, 1.0)? } else { s.parse::<f64>().ok()? };
                Some((v.clamp(0.0, 1.0) * 255.0).round() as u8)
            }
        }
    };
    let clamp8 = |v: f64| v.clamp(0.0, 255.0).round() as u8;
    match func {
        "rgb" | "rgba" if nums.len() >= 3 => Some([clamp8(num(nums[0], 255.0)?), clamp8(num(nums[1], 255.0)?), clamp8(num(nums[2], 255.0)?), alpha(3)?]),
        "hsl" | "hsla" if nums.len() >= 3 => {
            let h = nums[0].trim_end_matches("deg").parse::<f64>().ok()?.rem_euclid(360.0) / 360.0;
            let s = num(nums[1], 1.0)?.clamp(0.0, 1.0);
            let l = num(nums[2], 1.0)?.clamp(0.0, 1.0);
            let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
            let p = 2.0 * l - q;
            let ch = |mut t: f64| {
                t = t.rem_euclid(1.0);
                let v = if t < 1.0 / 6.0 { p + (q - p) * 6.0 * t } else if t < 0.5 { q } else if t < 2.0 / 3.0 { p + (q - p) * (2.0 / 3.0 - t) * 6.0 } else { p };
                clamp8(v * 255.0)
            };
            Some([ch(h + 1.0 / 3.0), ch(h), ch(h - 1.0 / 3.0), alpha(3)?])
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        assert_eq!(parse_css_colour("#d0302f"), Some([0xd0, 0x30, 0x2f, 255]));
        assert_eq!(parse_css_colour("#fff"), Some([255, 255, 255, 255]));
        assert_eq!(parse_css_colour("#d0302fcc"), Some([0xd0, 0x30, 0x2f, 0xcc]));
        assert_eq!(parse_css_colour("Magenta"), Some([255, 0, 255, 255]));
        assert_eq!(parse_css_colour("rgb(1, 2, 3)"), Some([1, 2, 3, 255]));
        assert_eq!(parse_css_colour("rgba(1,2,3,0.5)"), Some([1, 2, 3, 128]));
        assert_eq!(parse_css_colour("hsl(0 100% 50%)"), Some([255, 0, 0, 255]));
        assert_eq!(parse_css_colour("hsl(120, 100%, 25% / 0.5)"), Some([0, 128, 0, 128]));
        for bad in ["", "#ggg", "#12345", "url(x)", "rgb()", "notacolour"] {
            assert_eq!(parse_css_colour(bad), None, "{bad}");
        }
    }
}
