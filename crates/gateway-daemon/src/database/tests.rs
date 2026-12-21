use super::*;
use std::time::Instant;

#[test]
fn bounds_reject_invalid_settings() {
    assert_eq!(setting(Err(env::VarError::NotPresent), 4, 64), Ok(4));
    assert_eq!(setting(Ok("64".into()), 4, 64), Ok(64));
    for raw in ["", "0", "65", "-1", "secret"] {
        assert_eq!(
            setting(Ok(raw.into()), 4, 64),
            Err(DatabaseError::Configuration)
        );
    }
}

#[test]
fn plaintext_is_explicit_and_local_only() {
    for dsn in [
        "host=example.org",
        "host=localhost",
        "host=127.0.0.1,example.org",
        "host=127.0.0.1 hostaddr=192.0.2.1",
        "hostaddr=127.0.0.1",
        "host=::",
    ] {
        let config = format!("{dsn} sslmode=disable password=secret")
            .parse()
            .unwrap();
        assert!(matches!(
            Manager::new(config),
            Err(DatabaseError::Configuration)
        ));
    }
    for host in ["127.0.0.1", "::1"] {
        let config = format!("host={host} sslmode=disable").parse().unwrap();
        assert!(Manager::new(config).unwrap().tls.is_none());
    }
    #[cfg(unix)]
    assert!(
        Manager::new("host=/tmp sslmode=disable".parse().unwrap())
            .unwrap()
            .tls
            .is_none()
    );
    assert_eq!(
        Database::parse("password=secret invalid=secret").err(),
        Some(DatabaseError::Configuration)
    );
}

#[test]
fn network_defaults_to_verified_tls() {
    for dsn in [
        "host=127.0.0.1",
        "host=db.example sslmode=prefer",
        "host=db.example sslmode=require",
    ] {
        let manager = Manager::new(dsn.parse().unwrap()).unwrap();
        assert!(manager.tls.is_some());
        assert_eq!(manager.config.get_ssl_mode(), SslMode::Require);
    }
}

#[test]
fn no_fallback_to_plaintext() {
    // Reply to the PostgreSQL SSLRequest just as a server without TLS would.
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let manager = Manager::new(
        format!("host=127.0.0.1 port={port} user=test password=secret")
            .parse()
            .unwrap(),
    )
    .unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut packet = [0; 8];
        socket.read_exact(&mut packet).unwrap();
        assert_eq!(packet, [0, 0, 0, 8, 4, 210, 22, 47]);
        socket.write_all(b"N").unwrap();
        assert_eq!(socket.read(&mut packet).unwrap(), 0);
    });
    let result = manager.connect();
    server.join().unwrap();
    assert!(matches!(result, Err(DatabaseError::Connect)));
}

#[test]
#[ignore = "tests/scripts/test-database-tls.py supplies a disposable TLS server"]
fn verified_pool_lifecycle() {
    let dsn = env::var("CG_COGNITIVE_TEST_DATABASE").unwrap();
    let pool = Database::parse(&dsn).unwrap();
    let mut first = pool.get().unwrap();
    let ssl: bool = first
        .query_one(
            "SELECT ssl FROM pg_stat_ssl WHERE pid=pg_backend_pid()",
            &[],
        )
        .unwrap()
        .get(0);
    assert!(ssl);
    let spoof = dsn.replace("host=127.0.0.1", "host=wrong.invalid hostaddr=127.0.0.1");
    let wrong = Manager::new(spoof.parse().unwrap()).unwrap();
    assert!(matches!(wrong.connect(), Err(DatabaseError::Connect)));
    let mut untrusted = Manager::new(dsn.parse().unwrap()).unwrap();
    untrusted.tls = Some(
        connector(RootCertStore::from_iter(
            webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
        ))
        .unwrap(),
    );
    assert!(matches!(untrusted.connect(), Err(DatabaseError::Connect)));

    std::thread::scope(|scope| {
        let second = scope.spawn(|| {
            let mut other = pool.get().unwrap();
            other.batch_execute("SELECT 1").unwrap();
            other
        });
        first.batch_execute("SELECT 1").unwrap();
        let _held = second.join().unwrap();
        let start = Instant::now();
        assert_eq!(pool.get().err(), Some(DatabaseError::CheckoutTimeout));
        assert!((Duration::from_millis(900)..Duration::from_secs(3)).contains(&start.elapsed()));
    });
    drop(first);
    let signal = std::path::PathBuf::from(env::var_os("CG_TEST_RESTART_SIGNAL").unwrap());
    std::fs::write(&signal, "ready").unwrap();
    let start = Instant::now();
    while signal.exists() {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut recovered = pool.get().unwrap();
    let timeout: String = recovered
        .query_one("SHOW statement_timeout", &[])
        .unwrap()
        .get(0);
    assert_eq!(timeout, "5s");
}

#[test]
#[ignore = "requires an exclusive disposable cognitive-test-host"]
fn runtime_rechecks_schema_and_rejects_migration_login() {
    let admin = env::var("CG_TEST_ADMIN_DATABASE").unwrap();
    let pool = Database::parse(&env::var("CG_COGNITIVE_TEST_DATABASE").unwrap()).unwrap();
    let owner = Database::parse(&admin).unwrap();
    assert_eq!(owner.get().err(), Some(DatabaseError::Schema));
    pool.get().unwrap();
    let mut setup = Client::connect(&admin, NoTls).unwrap();
    for change in [
        "UPDATE cg_schema_version SET version=2",
        "UPDATE cg_schema_version SET version=4",
        "DELETE FROM cg_schema_version",
        "DROP TABLE cg_schema_version",
    ] {
        setup.batch_execute(change).unwrap();
        assert_eq!(pool.get().err(), Some(DatabaseError::Schema));
    }
}
