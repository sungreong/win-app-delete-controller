use crate::{
    installed_app::InstalledApp,
    settings::AppSettings,
    uninstaller::{UninstallReadiness, UninstallTarget},
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const FILTERS: [(&str, &str); 7] = [
    ("selectable", "제거 가능"),
    ("verified", "제거기 확인"),
    ("shell", "셸 확인 필요"),
    ("recovered", "경로 복구"),
    ("unsupported", "제거기 없음"),
    ("blocked", "제거 제한"),
    ("all", "모든 상태"),
];

fn rank(app: &InstalledApp) -> u8 {
    if app.no_remove {
        return 4;
    }
    match app.prepared.assessment.status {
        UninstallReadiness::Verified => 0,
        UninstallReadiness::Recovered => 1,
        UninstallReadiness::NeedsShell => 2,
        UninstallReadiness::Unsupported => 3,
    }
}

#[derive(Default)]
pub struct Catalog {
    pub apps: Vec<InstalledApp>,
    pub publishers: Vec<String>,
    by_id: HashMap<String, usize>,
    pub selected: HashSet<String>,
    visible: Arc<[usize]>,
    pub hidden_count: usize,
    pub removable_count: usize,
    last: Option<AppSettings>,
}

impl Catalog {
    pub fn new(apps: Vec<InstalledApp>) -> Self {
        let mut publishers: Vec<_> = apps.iter().filter_map(|a| a.publisher.clone()).collect();
        publishers.sort_by_cached_key(|p| p.to_lowercase());
        publishers.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        Self {
            by_id: apps
                .iter()
                .enumerate()
                .map(|(i, a)| (a.id.clone(), i))
                .collect(),
            hidden_count: apps.iter().filter(|a| a.is_system_component).count(),
            removable_count: apps.iter().filter(|a| a.selectable()).count(),
            publishers,
            apps,
            ..Self::default()
        }
    }

    pub fn get(&self, id: &str) -> Option<&InstalledApp> {
        self.by_id.get(id).map(|&i| &self.apps[i])
    }

    pub fn replace(&mut self, mut new: Self, settings: &mut AppSettings) {
        let mut selected = std::mem::take(&mut self.selected);
        selected.retain(|id| {
            new.get(id).is_some_and(|app| {
                app.selectable()
                    && self.get(id).is_some_and(|old| {
                        old.uninstall_string == app.uninstall_string
                            && old.display_name == app.display_name
                    })
            })
        });
        new.selected = selected;
        if !settings.publisher_filter.is_empty()
            && !new
                .publishers
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&settings.publisher_filter))
        {
            settings.publisher_filter.clear();
        }
        *self = new;
    }

    pub fn selected_apps(&self) -> impl Iterator<Item = &InstalledApp> {
        self.selected
            .iter()
            .filter_map(|id| self.get(id))
            .filter(|a| a.selectable())
    }

    pub fn targets(&self) -> Vec<UninstallTarget> {
        let mut apps: Vec<_> = self.selected_apps().collect();
        apps.sort_unstable_by_key(|a| (a.sort_name(), &a.id));
        apps.into_iter().map(UninstallTarget::from).collect()
    }

    pub fn results(&mut self, s: &AppSettings) -> (Arc<[usize]>, bool) {
        if let Some(prev) = &mut self.last {
            prev.show_details = s.show_details;
            if prev == s {
                return (self.visible.clone(), false);
            }
        }
        let reset = self.last.is_some();
        self.last = Some(s.clone());
        let terms: Vec<_> = s.query.split_whitespace().map(str::to_lowercase).collect();
        let mut indices: Vec<_> = self
            .apps
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                if !s.include_system_components && a.is_system_component {
                    return None;
                }
                if !s.publisher_filter.is_empty()
                    && !a.publisher_text().eq_ignore_ascii_case(&s.publisher_filter)
                {
                    return None;
                }
                let matches = match s.uninstall_filter.as_str() {
                    "all" => s.show_no_remove || !a.no_remove,
                    "blocked" => a.no_remove,
                    "verified" => rank(a) == 0,
                    "recovered" => rank(a) == 1,
                    "shell" => rank(a) == 2,
                    "unsupported" => rank(a) == 3,
                    _ => a.selectable(),
                };
                (matches && a.matches_terms(&terms)).then_some(i)
            })
            .collect();
        indices.sort_unstable_by(|&i, &j| {
            let (a, b) = (&self.apps[i], &self.apps[j]);
            s.sort.compare(a, b, || rank(a).cmp(&rank(b)))
        });
        self.visible = indices.into();
        (self.visible.clone(), reset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(name: &str, blocked: bool) -> InstalledApp {
        InstalledApp::new(
            name.into(),
            name.into(),
            Some("Studio".into()),
            None,
            None,
            None,
            None,
            "msiexec.exe /X{example}".into(),
            String::new(),
            false,
            blocked,
        )
    }
    #[test]
    fn caches_until_filter_changes_and_drops_blocked_selections() {
        let mut data = Catalog::new(vec![app("Alpha", false), app("Beta", true)]);
        let mut s = AppSettings {
            publisher_filter: "studio".into(),
            query: "ALPHA stu".into(),
            ..Default::default()
        };
        let (first, _) = data.results(&s);
        assert_eq!(&*first, &[0]);
        s.show_details = true;
        assert!(Arc::ptr_eq(&first, &data.results(&s).0));
        data.selected.insert("Alpha".into());
        s.query.clear();
        s.show_no_remove = false;
        s.uninstall_filter = "blocked".into();
        assert_eq!(&*data.results(&s).0, &[1]);
        data.replace(Catalog::new(vec![app("Alpha", true)]), &mut s);
        assert!(data.selected.is_empty());
    }
}
