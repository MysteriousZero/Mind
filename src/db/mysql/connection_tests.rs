use super::parse_mysql_port;

#[test]
fn validates_mysql_port_range() {
    assert_eq!(parse_mysql_port("").unwrap(), 3306);
    assert_eq!(parse_mysql_port("3307").unwrap(), 3307);
    assert!(parse_mysql_port("0").is_err());
    assert!(parse_mysql_port("65536").is_err());
    assert!(parse_mysql_port("abc").is_err());
}
