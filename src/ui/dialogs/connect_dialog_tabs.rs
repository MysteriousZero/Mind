use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, Label, Orientation, ToggleButton};

pub(super) struct ComingSoonDbms {
    icon_name: &'static str,
    label: &'static str,
    tooltip_name: &'static str,
}

pub(super) const COMING_SOON_DBMS: &[ComingSoonDbms] = &[
    ComingSoonDbms {
        icon_name: "redis",
        label: "Redis",
        tooltip_name: "Redis",
    },
    ComingSoonDbms {
        icon_name: "mariadb",
        label: "MariaDB",
        tooltip_name: "MariaDB",
    },
    ComingSoonDbms {
        icon_name: "sqlserver",
        label: "SQL Server",
        tooltip_name: "SQL Server",
    },
    ComingSoonDbms {
        icon_name: "duckdb",
        label: "DuckDB",
        tooltip_name: "DuckDB",
    },
    ComingSoonDbms {
        icon_name: "oracle",
        label: "Oracle",
        tooltip_name: "Oracle Database",
    },
    ComingSoonDbms {
        icon_name: "clickhouse",
        label: "ClickHouse",
        tooltip_name: "ClickHouse",
    },
    ComingSoonDbms {
        icon_name: "cockroachdb",
        label: "CockroachDB",
        tooltip_name: "CockroachDB",
    },
    ComingSoonDbms {
        icon_name: "cassandra",
        label: "Cassandra",
        tooltip_name: "Apache Cassandra",
    },
    ComingSoonDbms {
        icon_name: "snowflake",
        label: "Snowflake",
        tooltip_name: "Snowflake",
    },
    ComingSoonDbms {
        icon_name: "dynamodb",
        label: "DynamoDB",
        tooltip_name: "Amazon DynamoDB",
    },
    ComingSoonDbms {
        icon_name: "elasticsearch",
        label: "Elasticsearch",
        tooltip_name: "Elasticsearch",
    },
    ComingSoonDbms {
        icon_name: "bigquery",
        label: "BigQuery",
        tooltip_name: "Google BigQuery",
    },
    ComingSoonDbms {
        icon_name: "neo4j",
        label: "Neo4j",
        tooltip_name: "Neo4j",
    },
    ComingSoonDbms {
        icon_name: "influxdb",
        label: "InfluxDB",
        tooltip_name: "InfluxDB",
    },
];

fn build_tab_content(icon_name: &str, label_text: &str) -> GtkBox {
    let content = GtkBox::new(Orientation::Vertical, 5);
    content.set_halign(Align::Center);
    content.set_valign(Align::Center);

    let img = icon::dbms_image(icon_name, 26);
    img.set_halign(Align::Center);

    let label = Label::new(Some(label_text));
    label.add_css_class("caption");
    label.set_halign(Align::Center);

    content.append(&img);
    content.append(&label);
    content
}

pub(super) fn build_active_tab(icon_name: &str, label_text: &str) -> ToggleButton {
    let tab = ToggleButton::new();
    tab.add_css_class("dbms-tab");
    tab.set_hexpand(true);
    tab.set_child(Some(&build_tab_content(icon_name, label_text)));
    tab
}

fn coming_soon_tooltip(name: &str) -> String {
    format!("{name} coming soon")
}

pub(super) fn build_muted_tab(spec: &ComingSoonDbms) -> Button {
    let tab = Button::new();
    let tooltip = coming_soon_tooltip(spec.tooltip_name);
    tab.add_css_class("flat");
    tab.add_css_class("dbms-tab-muted");
    tab.set_hexpand(true);
    tab.set_focusable(false);
    tab.set_tooltip_text(Some(&tooltip));
    tab.update_property(&[gtk::accessible::Property::Label(&tooltip)]);
    tab.update_state(&[gtk::accessible::State::Disabled(true)]);
    tab.set_child(Some(&build_tab_content(spec.icon_name, spec.label)));
    tab
}

#[cfg(test)]
mod tests {
    use super::{COMING_SOON_DBMS, coming_soon_tooltip};

    #[test]
    fn formats_coming_soon_tooltips_for_muted_dbms_tabs() {
        let tooltips: Vec<String> = COMING_SOON_DBMS
            .iter()
            .map(|spec| coming_soon_tooltip(spec.tooltip_name))
            .collect();
        assert_eq!(
            tooltips,
            vec![
                "Redis coming soon",
                "MariaDB coming soon",
                "SQL Server coming soon",
                "DuckDB coming soon",
                "Oracle Database coming soon",
                "ClickHouse coming soon",
                "CockroachDB coming soon",
                "Apache Cassandra coming soon",
                "Snowflake coming soon",
                "Amazon DynamoDB coming soon",
                "Elasticsearch coming soon",
                "Google BigQuery coming soon",
                "Neo4j coming soon",
                "InfluxDB coming soon",
            ]
        );
    }
}
