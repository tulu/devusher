use super::*;
use crate::config::Config;

fn services(json: &str) -> Vec<Service> {
    Config::from_json(json).unwrap().services
}

fn section(name: Option<&str>, services: &[usize]) -> Section {
    Section {
        name: name.map(str::to_string),
        services: services.to_vec(),
    }
}

#[test]
fn without_groups_everything_is_one_unnamed_section_in_config_order() {
    let list = services(
        r#"{"services":[
          {"name":"Web","url":"http://localhost:3000"},
          {"name":"Db","tcp":5432},
          {"name":"Api","url":"http://localhost:3001"}
        ]}"#,
    );
    let sections = sections(&list);
    assert_eq!(sections, [section(None, &[0, 1, 2])]);
    assert_eq!(display_order(&sections), [0, 1, 2]);
}

#[test]
fn when_every_service_has_a_group_there_is_no_unnamed_section() {
    let list = services(
        r#"{"services":[
          {"name":"Web","group":"Apps","url":"http://localhost:3000"},
          {"name":"Api","group":"Apps","url":"http://localhost:3001"},
          {"name":"Db","group":"Data","tcp":5432}
        ]}"#,
    );
    assert_eq!(
        sections(&list),
        [section(Some("Apps"), &[0, 1]), section(Some("Data"), &[2])]
    );
}

#[test]
fn services_without_a_group_go_last() {
    let list = services(
        r#"{"services":[
          {"name":"Loose","url":"http://localhost:1"},
          {"name":"Web","group":"Apps","url":"http://localhost:3000"},
          {"name":"Other","tcp":2},
          {"name":"Db","group":"Data","tcp":5432}
        ]}"#,
    );
    let sections = sections(&list);
    assert_eq!(
        sections,
        [
            section(Some("Apps"), &[1]),
            section(Some("Data"), &[3]),
            section(None, &[0, 2]),
        ]
    );
    assert_eq!(display_order(&sections), [1, 3, 0, 2]);
}

#[test]
fn interleaved_groups_are_gathered_in_order_of_first_appearance() {
    let list = services(
        r#"{"services":[
          {"name":"A1","group":"A","tcp":1},
          {"name":"B1","group":"B","tcp":2},
          {"name":"A2","group":"A","tcp":3},
          {"name":"C1","group":"C","tcp":4},
          {"name":"B2","group":"B","tcp":5},
          {"name":"A3","group":"A","tcp":6}
        ]}"#,
    );
    let sections = sections(&list);
    assert_eq!(
        sections,
        [
            section(Some("A"), &[0, 2, 5]),
            section(Some("B"), &[1, 4]),
            section(Some("C"), &[3]),
        ]
    );
    assert_eq!(display_order(&sections), [0, 2, 5, 1, 4, 3]);
}

#[test]
fn empty_and_whitespace_groups_count_as_no_group() {
    let list = services(
        r#"{"services":[
          {"name":"Empty","group":"","tcp":1},
          {"name":"Blank","group":" \t ","tcp":2},
          {"name":"Web","group":"Apps","tcp":3},
          {"name":"Plain","tcp":4}
        ]}"#,
    );
    assert_eq!(list[1].group_name(), None);
    assert_eq!(
        sections(&list),
        [section(Some("Apps"), &[2]), section(None, &[0, 1, 3])]
    );
}

#[test]
fn only_blank_groups_means_no_headers() {
    let list = services(
        r#"{"services":[
          {"name":"Empty","group":"","tcp":1},
          {"name":"Blank","group":"   ","tcp":2}
        ]}"#,
    );
    assert_eq!(sections(&list), [section(None, &[0, 1])]);
}

#[test]
fn names_are_trimmed_then_compared_exactly() {
    let list = services(
        r#"{"services":[
          {"name":"A","group":"Apps","tcp":1},
          {"name":"B","group":"  Apps ","tcp":2},
          {"name":"C","group":"apps","tcp":3},
          {"name":"D","group":"APPS","tcp":4}
        ]}"#,
    );
    assert_eq!(
        sections(&list),
        [
            section(Some("Apps"), &[0, 1]),
            section(Some("apps"), &[2]),
            section(Some("APPS"), &[3]),
        ]
    );
}

#[test]
fn a_group_named_ungrouped_is_an_ordinary_group() {
    let list = services(
        r#"{"services":[
          {"name":"Loose","tcp":1},
          {"name":"A","group":"Ungrouped","tcp":2},
          {"name":"B","group":"Apps","tcp":3},
          {"name":"C","group":"Ungrouped","tcp":4}
        ]}"#,
    );
    assert_eq!(
        sections(&list),
        [
            section(Some("Ungrouped"), &[1, 3]),
            section(Some("Apps"), &[2]),
            section(None, &[0]),
        ]
    );
}

#[test]
fn tabless_services_belong_to_their_group() {
    let list = services(
        r#"{"services":[
          {"name":"Web","group":"Apps","url":"http://localhost:3000"},
          {"name":"Db","group":"Data","tcp":5432},
          {"name":"Worker","group":"Apps","check":"docker","container":"worker"},
          {"name":"Queue","tcp":5672}
        ]}"#,
    );
    assert!(!list[1].has_tab() && !list[2].has_tab() && !list[3].has_tab());
    assert_eq!(
        sections(&list),
        [
            section(Some("Apps"), &[0, 2]),
            section(Some("Data"), &[1]),
            section(None, &[3]),
        ]
    );
}

#[test]
fn no_services_no_sections() {
    assert_eq!(sections(&[]), []);
    assert_eq!(display_order(&[]), Vec::<usize>::new());
}

#[test]
fn the_example_config_interleaves_groups_and_keeps_one_ungrouped_service() {
    let list = Config::from_json(include_str!("../../examples/devusher.json"))
        .unwrap()
        .services;
    let sections = sections(&list);
    let names: Vec<Option<&str>> = sections.iter().map(|s| s.name.as_deref()).collect();
    assert_eq!(
        names,
        [Some("demo apps"), Some("edge cases"), Some("checks"), None]
    );
    let order = display_order(&sections);
    assert_ne!(
        order,
        (0..list.len()).collect::<Vec<_>>(),
        "not interleaved"
    );
    let ungrouped = &sections.last().unwrap().services;
    assert_eq!(ungrouped.len(), 1);
    assert_eq!(list[ungrouped[0]].name, "example.com");
}
