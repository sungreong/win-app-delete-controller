use crate::uninstaller::PreparedCommand;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstallDate {
    year: u16,
    month: u16,
    day: u16,
}

impl InstallDate {
    fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let (year, month, day) = if raw.len() == 8 && raw.bytes().all(|byte| byte.is_ascii_digit())
        {
            (&raw[..4], &raw[4..6], &raw[6..])
        } else {
            let separator = raw.chars().nth(4)?;
            if !matches!(separator, '-' | '/' | '.') {
                return None;
            }
            let (year, rest) = raw.split_once(separator)?;
            let (month, day) = rest.split_once(separator)?;
            if year.len() != 4
                || !(1..=2).contains(&month.len())
                || !(1..=2).contains(&day.len())
                || ![year, month, day]
                    .iter()
                    .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
            {
                return None;
            }
            (year, month, day)
        };

        let year: u16 = year.parse().ok()?;
        let month: u16 = month.parse().ok()?;
        let day: u16 = day.parse().ok()?;
        let days_in_month = match month {
            2 if year.is_multiple_of(4)
                && (!year.is_multiple_of(100) || year.is_multiple_of(400)) =>
            {
                29
            }
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            _ => return None,
        };
        (year > 0 && (1..=days_in_month).contains(&day)).then_some(Self { year, month, day })
    }
}

impl fmt::Display for InstallDate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{:04}-{:02}-{:02}",
            self.year, self.month, self.day
        )
    }
}

#[derive(Clone, Debug)]
pub struct InstalledApp {
    pub id: String,
    pub display_name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<String>,
    pub estimated_size_kb: Option<u32>,
    pub raw_install_date: Option<String>,
    pub uninstall_string: String,
    pub registry_path: String,
    pub prepared: PreparedCommand,
    pub launch: crate::launch::LaunchInfo,
    size_label: String,
    date_label: String,
    pub is_system_component: bool,
    pub no_remove: bool,
    search_blob: String,
    sort_name: String,
    sort_publisher: Option<String>,
    sort_version: Option<String>,
    install_date: Option<InstallDate>,
}

impl InstalledApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: String,
        display_name: String,
        publisher: Option<String>,
        version: Option<String>,
        install_location: Option<String>,
        estimated_size_kb: Option<u32>,
        raw_install_date: Option<String>,
        uninstall_string: String,
        registry_path: String,
        is_system_component: bool,
        no_remove: bool,
    ) -> Self {
        let install_date = raw_install_date.as_deref().and_then(InstallDate::parse);
        let sort_name = display_name.to_lowercase();
        let sort_publisher = publisher.as_ref().map(|value| value.to_lowercase());
        let sort_version = version.as_ref().map(|value| value.to_lowercase());
        let date_label = install_date
            .map(|d| d.to_string())
            .unwrap_or_else(|| "-".into());
        let size_label = estimated_size_kb
            .map(|kb| format_size(kb.into()))
            .unwrap_or_else(|| "-".into());
        let search_blob = [
            display_name.as_str(),
            publisher.as_deref().unwrap_or_default(),
            version.as_deref().unwrap_or_default(),
            install_location.as_deref().unwrap_or_default(),
            raw_install_date.as_deref().unwrap_or_default(),
            date_label.as_str(),
            size_label.as_str(),
            &estimated_size_kb
                .map(|size| size.to_string())
                .unwrap_or_default(),
            registry_path.as_str(),
        ]
        .join(" ")
        .to_lowercase();

        Self {
            id,
            display_name,
            publisher,
            version,
            install_location,
            estimated_size_kb,
            raw_install_date,
            prepared: PreparedCommand::new(&uninstall_string),
            launch: Default::default(),
            size_label,
            date_label,
            uninstall_string,
            registry_path,
            is_system_component,
            no_remove,
            search_blob,
            sort_name,
            sort_publisher,
            sort_version,
            install_date,
        }
    }

    pub fn matches_terms(&self, terms: &[String]) -> bool {
        terms.iter().all(|term| self.search_blob.contains(term))
    }

    pub fn sort_name(&self) -> &str {
        &self.sort_name
    }

    pub fn sort_publisher(&self) -> Option<&str> {
        self.sort_publisher.as_deref()
    }

    pub fn sort_version(&self) -> Option<&str> {
        self.sort_version.as_deref()
    }

    pub fn install_date(&self) -> Option<InstallDate> {
        self.install_date
    }

    pub fn publisher_text(&self) -> &str {
        self.publisher.as_deref().unwrap_or("-")
    }

    pub fn version_text(&self) -> &str {
        self.version.as_deref().unwrap_or("-")
    }

    pub fn location_text(&self) -> &str {
        self.install_location.as_deref().unwrap_or("-")
    }

    pub fn size_text(&self) -> &str {
        &self.size_label
    }

    pub fn install_date_text(&self) -> &str {
        &self.date_label
    }

    pub fn selectable(&self) -> bool {
        !self.no_remove && self.prepared.assessment.is_selectable()
    }
}

pub fn format_size(kb: u64) -> String {
    match kb {
        0..=1023 => format!("{kb} KB"),
        1024..=1048575 => format!("{:.0} MB", kb as f64 / 1024.0),
        _ => format!("{:.1} GB", kb as f64 / 1048576.0),
    }
}
