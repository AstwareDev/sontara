//! Chart time ranges, shared by the terminal and desktop apps.

/// Chart time ranges, shown as tabs on the chart panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub enum Range {
    Day1,
    Day5,
    Month1,
    Month6,
    Year1,
    Year5,
}

impl Range {
    pub const ALL: [Range; 6] = [Range::Day1, Range::Day5, Range::Month1, Range::Month6, Range::Year1, Range::Year5];

    pub fn label(self) -> &'static str {
        match self {
            Range::Day1 => "1d",
            Range::Day5 => "5d",
            Range::Month1 => "1m",
            Range::Month6 => "6m",
            Range::Year1 => "1y",
            Range::Year5 => "5y",
        }
    }

    pub fn parse(s: &str) -> Option<Range> {
        Range::ALL.into_iter().find(|r| r.label().eq_ignore_ascii_case(s))
    }
}
