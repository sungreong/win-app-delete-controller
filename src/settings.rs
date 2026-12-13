use std::env;
use std::fs;
use std::path::PathBuf;

use crate::app_sort::{AppSort, SortKey};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub query: String,
    pub publisher_filter: String,
    pub uninstall_filter: String,
    pub page_size: usize,
    pub sort: AppSort,
    pub include_system_components: bool,
    pub show_no_remove: bool,
    pub show_details: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            query: String::new(),
            publisher_filter: String::new(),
            uninstall_filter: "selectable".to_owned(),
            page_size: 50,
            sort: AppSort::default(),
            include_system_components: false,
            show_no_remove: true,
            show_details: false,
        }
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let contents = fs::read_to_string(settings_path())
            .or_else(|_| fs::read_to_string(legacy_settings_path()));
        let Ok(contents) = contents else {
            return Self::default();
        };

        Self::from_ini(&contents)
    }

    fn from_ini(contents: &str) -> Self {
        let mut settings = Self::default();
        let mut sort_key = None;
        let mut sort_descending = None;
        for line in contents.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };

            match key {
                "query" => settings.query = value.to_owned(),
                "publisher_filter" => settings.publisher_filter = value.to_owned(),
                "uninstall_filter" => settings.uninstall_filter = value.to_owned(),
                "page_size" => settings.page_size = parse_page_size(value),
                "sort_key" => sort_key = SortKey::from_setting(value),
                "sort_descending" => sort_descending = Some(parse_bool(value)),
                "include_system_components" => {
                    settings.include_system_components = parse_bool(value);
                }
                "show_no_remove" => settings.show_no_remove = parse_bool(value),
                "show_details" => settings.show_details = parse_bool(value),
                _ => {}
            }
        }

        if let Some(key) = sort_key {
            settings.sort = key.default_sort();
            if let Some(descending) = sort_descending {
                settings.sort.descending = descending;
            }
        }
        settings
    }

    pub fn save(&self) -> Result<(), String> {
        let path = settings_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }

        fs::write(path, self.to_ini()).map_err(|error| error.to_string())
    }

    fn to_ini(&self) -> String {
        format!(
            "query={}\npublisher_filter={}\nuninstall_filter={}\npage_size={}\nsort_key={}\nsort_descending={}\ninclude_system_components={}\nshow_no_remove={}\nshow_details={}\n",
            self.query.replace(['\r', '\n'], " "),
            self.publisher_filter.replace(['\r', '\n'], " "),
            self.uninstall_filter,
            self.page_size,
            self.sort.key.setting_value(),
            self.sort.descending,
            self.include_system_components,
            self.show_no_remove,
            self.show_details
        )
    }
}

fn settings_path() -> PathBuf {
    settings_base_dir()
        .join("AppRemovalManager")
        .join("settings.ini")
}

fn legacy_settings_path() -> PathBuf {
    settings_base_dir()
        .join("WinAppDeleteController")
        .join("settings.ini")
}

fn settings_base_dir() -> PathBuf {
    env::var_os("APPDATA")
        .or_else(|| env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

fn parse_bool(value: &str) -> bool {
    matches!(value.trim(), "true" | "1" | "yes" | "on")
}

fn parse_page_size(value: &str) -> usize {
    value
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|size| matches!(size, 25 | 50 | 100 | 200))
        .unwrap_or(50)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_sort_preferences_and_loads_older_settings() {
        let legacy = AppSettings::from_ini("query=example\npage_size=25\n");
        assert_eq!(legacy.query, "example");
        assert_eq!(legacy.page_size, 25);
        assert_eq!(legacy.sort, SortKey::Name.default_sort());

        let incomplete = AppSettings::from_ini("sort_key=install_date\n");
        assert_eq!(incomplete.sort, SortKey::InstallDate.default_sort());

        let oldest_first = AppSettings::from_ini("sort_descending=false\nsort_key=install_date\n");
        assert_eq!(oldest_first.sort.key, SortKey::InstallDate);
        assert!(!oldest_first.sort.descending);
        assert_eq!(AppSettings::from_ini(&oldest_first.to_ini()), oldest_first);
    }
}
