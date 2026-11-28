//! Formatting for the terminal: units, colours and aligned tables.

use std::io::IsTerminal;

use dive_core::units::{bar_to_psi, litres_to_cuft, metres_to_feet};

use crate::quantity::Units;

/// ANSI colours, switched off when the stream is not a terminal or `NO_COLOR` is set.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    on: bool,
}

fn no_color_env() -> bool {
    std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
}

impl Style {
    pub fn stdout() -> Self {
        Style {
            on: !no_color_env() && std::io::stdout().is_terminal(),
        }
    }

    pub fn stderr() -> Self {
        Style {
            on: !no_color_env() && std::io::stderr().is_terminal(),
        }
    }

    fn wrap(&self, code: &str, s: &str) -> String {
        if self.on {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }

    pub fn bold(&self, s: &str) -> String {
        self.wrap("1", s)
    }
    pub fn dim(&self, s: &str) -> String {
        self.wrap("2", s)
    }
    pub fn red(&self, s: &str) -> String {
        self.wrap("1;31", s)
    }
    pub fn yellow(&self, s: &str) -> String {
        self.wrap("33", s)
    }
    pub fn green(&self, s: &str) -> String {
        self.wrap("1;32", s)
    }
    pub fn cyan(&self, s: &str) -> String {
        self.wrap("36", s)
    }
}

/// Whole number when the value is (nearly) whole, else one decimal.
fn num(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v)
    } else {
        format!("{:.1}", v)
    }
}

/// Unit-aware formatting of engine values (metres, bar, litres).
#[derive(Debug, Clone, Copy)]
pub struct Fmt {
    pub units: Units,
}

impl Fmt {
    pub fn depth(&self, m: f64) -> String {
        match self.units {
            Units::Metric => format!("{} m", num(m)),
            Units::Imperial => format!("{:.0} ft", metres_to_feet(m)),
        }
    }

    /// Depth with one decimal in metres and whole feet, chosen unit first.
    pub fn depth_both(&self, m: f64) -> String {
        let metres = format!("{:.1} m", m);
        let feet = format!("{:.0} ft", metres_to_feet(m));
        match self.units {
            Units::Metric => format!("{metres} ({feet})"),
            Units::Imperial => format!("{feet} ({metres})"),
        }
    }

    /// Two depths sharing one unit: "0 → 98 ft".
    pub fn depth_range(&self, from_m: f64, to_m: f64) -> String {
        match self.units {
            Units::Metric => format!("{} → {} m", num(from_m), num(to_m)),
            Units::Imperial => format!(
                "{:.0} → {:.0} ft",
                metres_to_feet(from_m),
                metres_to_feet(to_m)
            ),
        }
    }

    pub fn pressure(&self, bar: f64) -> String {
        match self.units {
            Units::Metric => format!("{:.0} bar", bar),
            Units::Imperial => format!("{:.0} psi", bar_to_psi(bar)),
        }
    }

    pub fn volume(&self, litres: f64) -> String {
        match self.units {
            Units::Metric => format!("{:.0} L", litres),
            Units::Imperial => format!("{:.1} cu ft", litres_to_cuft(litres)),
        }
    }

    pub fn sac(&self, l_min: f64) -> String {
        match self.units {
            Units::Metric => format!("{:.1} L/min", l_min),
            Units::Imperial => format!("{:.2} cu ft/min", litres_to_cuft(l_min)),
        }
    }

    pub fn rate(&self, m_min: f64) -> String {
        match self.units {
            Units::Metric => format!("{} m/min", num(m_min)),
            Units::Imperial => format!("{:.0} ft/min", metres_to_feet(m_min)),
        }
    }
}

/// Minutes as m:ss.
pub fn mmss(minutes: f64) -> String {
    let total = (minutes * 60.0).round().max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Characters a string takes on screen, ignoring ANSI colour codes.
pub fn visible_len(s: &str) -> usize {
    let mut n = 0;
    let mut in_escape = false;
    for c in s.chars() {
        if in_escape {
            if c == 'm' {
                in_escape = false;
            }
        } else if c == '\x1b' {
            in_escape = true;
        } else {
            n += 1;
        }
    }
    n
}

fn pad(s: &str, width: usize, align: Align) -> String {
    let fill = " ".repeat(width.saturating_sub(visible_len(s)));
    match align {
        Align::Left => format!("{s}{fill}"),
        Align::Right => format!("{fill}{s}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
}

/// An aligned table with a bold header, two spaces between columns.
pub fn table(headers: &[&str], align: &[Align], rows: &[Vec<String>], style: &Style) -> String {
    let mut widths: Vec<usize> = headers.iter().map(|h| visible_len(h)).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            widths[i] = widths[i].max(visible_len(cell));
        }
    }
    let line = |cells: Vec<String>| -> String {
        let joined = cells
            .iter()
            .enumerate()
            .map(|(i, c)| pad(c, widths[i], align[i]))
            .collect::<Vec<_>>()
            .join("  ");
        joined.trim_end().to_string()
    };
    let mut out = String::new();
    let header = line(headers.iter().map(|h| h.to_string()).collect());
    out.push_str(&style.bold(&header));
    out.push('\n');
    for row in rows {
        out.push_str(&line(row.clone()));
        out.push('\n');
    }
    out
}

/// "Label   value" lines with the labels padded to the same width.
pub fn pairs(items: &[(String, String)], indent: usize) -> String {
    let width = items.iter().map(|(k, _)| visible_len(k)).max().unwrap_or(0);
    let mut out = String::new();
    for (k, v) in items {
        out.push_str(&" ".repeat(indent));
        out.push_str(&pad(k, width, Align::Left));
        out.push_str("  ");
        out.push_str(v);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_as_mmss() {
        assert_eq!(mmss(10.0), "10:00");
        assert_eq!(mmss(30.0 / 18.0), "1:40");
        assert_eq!(mmss(0.0), "0:00");
        assert_eq!(mmss(59.999), "60:00");
    }

    #[test]
    fn ansi_codes_do_not_count() {
        assert_eq!(visible_len("\x1b[1;31mOK\x1b[0m"), 2);
        assert_eq!(visible_len("0 → 98 ft"), 9);
    }

    #[test]
    fn imperial_and_metric() {
        let imp = Fmt {
            units: Units::Imperial,
        };
        let met = Fmt {
            units: Units::Metric,
        };
        assert_eq!(imp.depth(30.48), "100 ft");
        assert_eq!(met.depth(30.0), "30 m");
        assert_eq!(met.depth(4.5), "4.5 m");
        assert_eq!(
            imp.pressure(dive_core::units::psi_to_bar(3000.0)),
            "3000 psi"
        );
        assert_eq!(met.pressure(200.0), "200 bar");
        assert_eq!(
            imp.volume(dive_core::units::cuft_to_litres(77.4)),
            "77.4 cu ft"
        );
        assert_eq!(
            imp.sac(dive_core::units::cuft_to_litres(0.6)),
            "0.60 cu ft/min"
        );
        assert_eq!(met.sac(17.0), "17.0 L/min");
    }

    #[test]
    fn table_aligns_columns() {
        let style = Style { on: false };
        let t = table(
            &["A", "Num"],
            &[Align::Left, Align::Right],
            &[
                vec!["long name".into(), "1".into()],
                vec!["x".into(), "100".into()],
            ],
            &style,
        );
        assert_eq!(t, "A          Num\nlong name    1\nx          100\n");
    }
}
