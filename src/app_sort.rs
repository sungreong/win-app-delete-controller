use std::cmp::Ordering;

use crate::installed_app::InstalledApp;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    #[default]
    Name,
    Publisher,
    Version,
    Size,
    InstallDate,
    Readiness,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppSort {
    pub key: SortKey,
    pub descending: bool,
}

impl SortKey {
    pub const ALL: [Self; 6] = [
        Self::Name,
        Self::Publisher,
        Self::Version,
        Self::Size,
        Self::InstallDate,
        Self::Readiness,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "앱 이름",
            Self::Publisher => "게시자",
            Self::Version => "버전",
            Self::Size => "크기",
            Self::InstallDate => "설치일",
            Self::Readiness => "제거 상태",
        }
    }

    pub fn setting_value(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Publisher => "publisher",
            Self::Version => "version",
            Self::Size => "size",
            Self::InstallDate => "install_date",
            Self::Readiness => "readiness",
        }
    }

    pub fn from_setting(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|key| key.setting_value() == value.trim())
    }

    pub fn default_sort(self) -> AppSort {
        AppSort {
            key: self,
            descending: matches!(self, Self::Size | Self::InstallDate),
        }
    }
}

impl AppSort {
    pub fn direction_label(self) -> &'static str {
        match (self.key, self.descending) {
            (SortKey::InstallDate, true) => "최신순",
            (SortKey::InstallDate, false) => "오래된 순",
            (SortKey::Size, true) => "큰 순",
            (SortKey::Size, false) => "작은 순",
            (_, true) => "내림차순",
            (_, false) => "오름차순",
        }
    }

    pub fn compare(
        self,
        left: &InstalledApp,
        right: &InstalledApp,
        compare_readiness: impl FnOnce() -> Ordering,
    ) -> Ordering {
        match self.key {
            SortKey::Name => self.in_direction(left.sort_name().cmp(right.sort_name())),
            SortKey::Publisher => {
                self.compare_optional(left.sort_publisher(), right.sort_publisher(), str::cmp)
            }
            SortKey::Version => {
                self.compare_optional(left.sort_version(), right.sort_version(), natural_cmp)
            }
            SortKey::Size => self.compare_optional(
                left.estimated_size_kb,
                right.estimated_size_kb,
                |left, right| left.cmp(&right),
            ),
            SortKey::InstallDate => {
                self.compare_optional(left.install_date(), right.install_date(), |left, right| {
                    left.cmp(&right)
                })
            }
            SortKey::Readiness => self.in_direction(compare_readiness()),
        }
        .then_with(|| left.sort_name().cmp(right.sort_name()))
        .then_with(|| left.id.cmp(&right.id))
    }

    fn in_direction(self, ordering: Ordering) -> Ordering {
        if self.descending {
            ordering.reverse()
        } else {
            ordering
        }
    }

    fn compare_optional<T>(
        self,
        left: Option<T>,
        right: Option<T>,
        compare: impl FnOnce(T, T) -> Ordering,
    ) -> Ordering {
        match (left, right) {
            (Some(left), Some(right)) => self.in_direction(compare(left, right)),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
    }
}

fn natural_cmp(mut left: &str, mut right: &str) -> Ordering {
    while let (Some(a), Some(b)) = (left.chars().next(), right.chars().next()) {
        if a.is_ascii_digit() && b.is_ascii_digit() {
            let left_rest = left.trim_start_matches(|ch: char| ch.is_ascii_digit());
            let right_rest = right.trim_start_matches(|ch: char| ch.is_ascii_digit());
            let left_number = left[..left.len() - left_rest.len()].trim_start_matches('0');
            let right_number = right[..right.len() - right_rest.len()].trim_start_matches('0');
            let ordering = left_number
                .len()
                .cmp(&right_number.len())
                .then_with(|| left_number.cmp(right_number));
            if ordering != Ordering::Equal {
                return ordering;
            }
            left = left_rest;
            right = right_rest;
        } else {
            let ordering = a.cmp(&b);
            if ordering != Ordering::Equal {
                return ordering;
            }
            left = &left[a.len_utf8()..];
            right = &right[b.len_utf8()..];
        }
    }
    left.cmp(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, date: Option<&str>, size: Option<u32>) -> InstalledApp {
        InstalledApp::new(
            name.to_owned(),
            name.to_owned(),
            None,
            None,
            None,
            size,
            date.map(str::to_owned),
            String::new(),
            String::new(),
            false,
            false,
        )
    }

    #[test]
    fn dates_sort_chronologically_with_unknown_dates_last_in_both_directions() {
        let mut apps = [
            app("Charlie", Some("2025/2/1"), None),
            app("No date", None, None),
            app("Bravo", Some("2025-13-01"), None),
            app("Alpha", Some("20240229"), None),
            app("Delta", Some("2025.02.01"), None),
        ];
        assert!(apps[0].matches_terms(&["2025-02-01".to_owned()]));
        assert_eq!(apps[3].install_date_text(), "2024-02-29");

        let mut sort = SortKey::InstallDate.default_sort();
        apps.sort_by(|left, right| sort.compare(left, right, || unreachable!()));
        assert_eq!(
            apps.each_ref().map(|app| app.display_name.as_str()),
            ["Charlie", "Delta", "Alpha", "Bravo", "No date"]
        );

        sort.descending = false;
        apps.sort_by(|left, right| sort.compare(left, right, || unreachable!()));
        assert_eq!(
            apps.each_ref().map(|app| app.display_name.as_str()),
            ["Alpha", "Charlie", "Delta", "Bravo", "No date"]
        );
    }

    #[test]
    fn unknown_size_stays_after_zero_in_both_directions() {
        let known = app("Known", None, Some(0));
        let unknown = app("Unknown", None, None);
        for descending in [true, false] {
            let sort = AppSort {
                key: SortKey::Size,
                descending,
            };
            assert_eq!(
                sort.compare(&known, &unknown, || unreachable!()),
                Ordering::Less
            );
        }
    }

    #[test]
    fn version_parts_compare_numerically_without_integer_overflow() {
        assert_eq!(natural_cmp("1.9", "1.10"), Ordering::Less);
        assert_eq!(natural_cmp("v01.2-rc2", "v1.2-rc10"), Ordering::Less);
        assert_eq!(
            natural_cmp("9", "99999999999999999999999999999999"),
            Ordering::Less
        );
    }
}
