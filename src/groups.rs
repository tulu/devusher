//! Sidebar sections: services gathered by `group`.
//!
//! Only the sidebar's display order comes from here. Everything else
//! (statuses, tabs, health reports, `select:<i>`) keeps using config indices.
//! Pure, so it is unit tested.

use serde::Serialize;

use crate::config::Service;

/// One block of the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Section {
    /// The group name, or `None` for services without a group (shown as
    /// "Ungrouped", or with no header at all when no service has a group).
    pub name: Option<String>,
    /// Config indices of its services, in config order.
    pub services: Vec<usize>,
}

/// Groups `services` for the sidebar. Named groups come in the order of their
/// first service in the config; services without a group go last, in one
/// unnamed section. When no service has a group, the result is a single
/// unnamed section with every service in config order.
pub fn sections(services: &[Service]) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut ungrouped = Vec::new();
    for (index, service) in services.iter().enumerate() {
        let Some(name) = service.group_name() else {
            ungrouped.push(index);
            continue;
        };
        match sections
            .iter_mut()
            .find(|section| section.name.as_deref() == Some(name))
        {
            Some(section) => section.services.push(index),
            None => sections.push(Section {
                name: Some(name.to_string()),
                services: vec![index],
            }),
        }
    }
    if !ungrouped.is_empty() {
        sections.push(Section {
            name: None,
            services: ungrouped,
        });
    }
    sections
}

/// Config indices in the order the sidebar shows them.
pub fn display_order(sections: &[Section]) -> Vec<usize> {
    sections
        .iter()
        .flat_map(|section| section.services.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests;
