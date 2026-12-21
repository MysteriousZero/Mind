use crate::db::connections::ConnectionProfile;
use std::path::Path;

pub fn format_profile_subtitle(profile: &ConnectionProfile) -> String {
    if profile.driver == "mongodb" {
        let cfg = profile.to_connection_config();
        if let Some(uri) = cfg.param("uri").map(str::trim).filter(|u| !u.is_empty()) {
            return crate::db::backend::sanitize_uri_credentials(uri);
        }
        return cfg
            .param("host")
            .filter(|h| !h.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| profile.path.clone());
    }
    if matches!(profile.driver.as_str(), "postgres" | "mysql") {
        let cfg = profile.to_connection_config();
        return cfg
            .param("host")
            .filter(|h| !h.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| profile.path.clone());
    }

    let parent = Path::new(&profile.path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| profile.path.clone());

    shorten_home_dir(&parent)
}

fn shorten_home_dir(path: &str) -> String {
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        if path == home {
            return "~".to_string();
        }
        if let Some(rest) = path.strip_prefix(&format!("{home}/")) {
            return format!("~/{rest}");
        }
    }
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::format_profile_subtitle;
    use crate::db::connections::ConnectionProfile;

    #[test]
    fn formats_postgres_and_sqlite_subtitles() {
        let pg = ConnectionProfile {
            id: 1,
            key: "postgres://db.acme.com:5432/analytics".into(),
            name: "prod-analytics".into(),
            path: "postgres://db.acme.com:5432/analytics".into(),
            driver: "postgres".into(),
            config_text: "host=db.acme.com\nport=5432\ndatabase=analytics\nuser=app".into(),
            pinned: false,
            last_opened_at: String::new(),
        };
        assert_eq!(format_profile_subtitle(&pg), "db.acme.com");

        let sqlite = ConnectionProfile {
            id: 2,
            key: "/tmp/work/shop/inventory.db".into(),
            name: "inventory.db".into(),
            path: "/tmp/work/shop/inventory.db".into(),
            driver: "sqlite".into(),
            config_text: String::new(),
            pinned: false,
            last_opened_at: String::new(),
        };
        assert_eq!(format_profile_subtitle(&sqlite), "/tmp/work/shop");

        let mysql = ConnectionProfile {
            id: 3,
            key: "mysql://mysql.acme.com:3306/shop".into(),
            name: "prod-mysql".into(),
            path: "mysql://mysql.acme.com:3306/shop".into(),
            driver: "mysql".into(),
            config_text: "host=mysql.acme.com\nport=3306\ndatabase=shop\nuser=app".into(),
            pinned: false,
            last_opened_at: String::new(),
        };
        assert_eq!(format_profile_subtitle(&mysql), "mysql.acme.com");
    }
}
