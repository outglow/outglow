use super::or;

#[test]
fn a_size_set_for_the_build_takes_the_place_of_the_role_s() {
    assert_eq!((or(Some(3), 8), or(Some(0), 8), or(None, 8)), (3, 0, 8));
}
