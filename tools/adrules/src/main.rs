use adblock::lists::{FilterSet, ParseOptions};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&a[1]).unwrap();
    let mut set = FilterSet::new(true);
    set.add_filter_list(text, ParseOptions::default());
    let (rules, _) = set.into_content_blocking().unwrap();
    eprintln!("{} rules", rules.len());
    std::fs::write(&a[2], serde_json::to_string(&rules).unwrap()).unwrap();
}
