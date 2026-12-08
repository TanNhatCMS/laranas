use app::services::upload_sessions::*;

#[test]
fn part_count_rounds_up() {
    assert_eq!(part_count(0, 10), 0);
    assert_eq!(part_count(1, 10), 1);
    assert_eq!(part_count(10, 10), 1);
    assert_eq!(part_count(11, 10), 2);
    assert_eq!(part_count(30, 10), 3);
}

#[test]
fn expected_sizes_sum_to_declared() {
    for (declared, part) in [(1, 10), (10, 10), (11, 10), (95, 10), (100, 7)] {
        let count = part_count(declared, part);
        let total: i64 = (0..count).map(|i| expected_part_size(declared, part, i)).sum();
        assert_eq!(total, declared, "declared={declared} part={part}");
    }
    assert_eq!(expected_part_size(25, 10, 2), 5);
    assert_eq!(expected_part_size(25, 10, 1), 10);
}

#[test]
fn missing_indexes_lists_gaps_in_order() {
    assert_eq!(missing_indexes(&[0, 2], 4), vec![1, 3]);
    assert!(missing_indexes(&[0, 1, 2], 3).is_empty());
    assert_eq!(missing_indexes(&[], 2), vec![0, 1]);
}

#[test]
fn part_path_is_deterministic_per_index() {
    assert_eq!(part_storage_path(4, 2), "uploads/4/2");
    assert_eq!(part_storage_path(4, 2), part_storage_path(4, 2));
}

#[test]
fn type_is_derived_from_extension() {
    assert_eq!(file_type_for_name("a.PNG"), "image");
    assert_eq!(file_type_for_name("b.pdf"), "document");
    assert_eq!(file_type_for_name("noext"), "file");
}
