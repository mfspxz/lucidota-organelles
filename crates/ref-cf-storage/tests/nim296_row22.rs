//! NIM-296 row 22 (C1+C2): D1 read-only SQL validator. No network, no token.
use ref_cf_storage::validate_read_only_sql;
#[test]
fn c1_r022_select_forms_allowed() {
    for sql in [
        "SELECT * FROM t WHERE id = ?",
        "WITH x AS (SELECT 1) SELECT * FROM x",
        "VALUES (1), (2)",
        "EXPLAIN QUERY PLAN SELECT * FROM t",
        "SELECT 'delete me' AS note",           // keyword in literal is data
        "SELECT * FROM t -- delete\nWHERE id = 1",
        "select count(*) from t;",
    ] {
        assert!(validate_read_only_sql(sql).is_ok(), "{sql}");
    }
}
#[test]
fn c2_r022_mutation_smuggling_refused() {
    for sql in [
        "INSERT INTO t VALUES (1)",
        "UPDATE t SET x = 1",
        "DELETE FROM t",
        "SELECT * FROM t; DROP TABLE t",
        "WITH x AS (SELECT 1) DELETE FROM t",
        "SELECT * INTO backup FROM t",
        "PRAGMA table_info(t)",
        "SELECT load_extension('evil.so')",
        "SELECT readfile('/etc/passwd')",
        "SELECT writefile('/tmp/x', 'y')",
        "SELECT * FROM pragma_table_info('t')",
        "/*x*/ INSERT INTO t VALUES (1)",
        "",
        "   ",
    ] {
        assert!(validate_read_only_sql(sql).is_err(), "{sql}");
    }
}
