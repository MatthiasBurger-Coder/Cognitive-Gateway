# Three Amigos-Abnahme für #274

Geprüfter Ausgangspunkt ist `8910ae1` mit lokalen Änderungen für den
installierten Before- und Modellpfad. Anforderungsanalyse, Architektur,
Automation und Evidenzprüfung sind Rollenprüfungen desselben Agenten.

| ID | Anforderung | Produktionspfad und Grundlage | Abnahme und vorhandene Evidenz | Status |
| --- | --- | --- | --- | --- |
| 274-1 | Unbekanntes Tool, Schema-, Inventar-, Policy- oder Consent-Abweichung führt zu null Dispatches | `cg-mcp` → `LocalSessionHost` → `SessionCoordinator` → CG-09 → ausgehendes MCP. Der Koordinator bindet geordnete Requests und Live-Consent an einen dauerhaften Effekt-Claim. | `output_verification`, `connector_proposals` und `installed_effect_denials_never_send_the_mutating_call` prüfen Modell- und Transportgrenzen. | VERIFIED |
| 274-2 | Ein erfolgreicher Tool-Return erfüllt das Ziel nicht | CG-14 wertet unabhängig erfasste After-Daten aus. Der Connector-Return liefert die kausale Änderungsreferenz. | `installed_authorized_model_effect_crosses_native_policy_and_mcp_once` prüft ACK ohne Zielbeleg. Der installierte After-Test deckt passendes und abweichendes Readback sowie vollständige Daten ohne Zielerfüllung ab. | VERIFIED |
| 274-3 | Zwei Schritte behalten vollständige Before-/After-Paare | `SessionCoordinator` archiviert vollständige Schrittpaare in PostgreSQL und lädt die Historie zur finalen CG-14-Prüfung. | `installed_two_step_effect_workflow_reloads_both_complete_pairs_after_restart` prüft die tatsächlichen Änderungen, getrennte Reads, Persistenz und einen Neustart zwischen den Schritten. | VERIFIED |
| 274-4 | Teilergebnis und unsicherer Effekt bleiben typisiert | Der Connector meldet Resultate, Fehlerordinal und Effektstatus. Das Journal persistiert den Claim vor dem Transport und behält dieses Ergebnis bei Recovery. | `installed_mutation_with_a_physically_lost_reply_remains_unknown` prüft eine tatsächlich verlorene Antwort und einen Batch mit bestätigtem ersten Ergebnis und unsicherem zweiten Effekt. Der installierte Recovery-Test injiziert einen abgelaufenen Crash-Checkpoint. | VERIFIED |

ADR-021 weist Sessionzustand und Zustimmung dem gemeinsamen Rust-Koordinator
zu. ADR-022 verlangt eine doppelte Bindung an aktuelle CG-09-Autorität und
die konkrete Transportausführung. `cg-local` und `cg-mcp` verwenden
dasselbe Session-Backend. Das Operatorverfahren zur Einwilligung darf deshalb
den bestehenden `VerifiedConsent`-Typ und das PostgreSQL-Register wiederverwenden.

| Grundlage und Eigentümer | Nachgewiesener Stand | Freigabe für den Verbraucher |
| --- | --- | --- |
| Native Host-Komposition #273 | Die installierte Konfiguration pinnt je Change-Schritt eine mutierende Projektion. Die native Adapterkomposition behält das vollständige Inventar für den Revisionsvergleich. | Leseaufrufe und Mutation verwenden getrennte Ressourcenzuteilungen und Capability-Zulassungen. |
| Consent #275 | `PostgresSessionStore::issue` und `VerifiedConsent::check_dispatch` stellen die bestehende Autorität bereit. | Der Koordinator persistiert Batchbindung und Approval-Revision. Das bestehende Register liefert den aktuellen Grant bei jeder Freigabe. |
| Effektbesitz #274 und Recovery #276 | Effekt-Claim und geordnete Resultate liegen im Sessionjournal. | Ein verlorener Status nach Freigabe bleibt `OutcomeUnknown`. Der generische Recovery-Verbraucher kann diesen Status aus dem Journal lesen. |
| After-Aufnahme #274 | `CompleteScopedSnapshot` und der Schrittprüfer validieren vollständige kausale Daten. | Der kontrollierte Provider liefert eine separat lesbare Änderungsreferenz. Der Collector bindet sie an den ursprünglichen Request und die authentifizierte Quelle. |

| Reihenfolge | Arbeit und Eigentümer | Freigabekriterium | Aufwand |
| --- | --- | --- | --- |
| 1 | #274 bindet den verifizierten Batch an die bestehende Consent-Autorität und prüft die Zustimmung vor der Freigabe erneut. | Echter MCP-Komponententest für unveränderte und zurückgezogene Einwilligung. | 0,5–1 Tag |
| 2 | Der installierte Daemon ergänzt die in #273 fehlende Mutation-Komposition. Der Koordinator bindet die #275-Einwilligung an dieselben Requests und persistiert Claim sowie Ergebnis. | Installierte Pause, Freigabe, Transport und Null-Aufruf-Szenarien mit PostgreSQL. | 2–4 Tage |
| 3 | Der Daemon erfasst kausales After je Schritt. Der Koordinator behält die vollständigen Paare und bindet die CG-14-Verifikation an die Sitzung. | Zwei reale kontrollierte Änderungen, unabhängige After-Reads, Negativfall mit unerfülltem Ziel und typisierte Teil-/Unsicherheitsszenarien. | 2–4 Tage |
| 4 | Frische Laufzeit-, Architektur- und Coverage-Evidenz für den gelieferten Kandidaten. | Quelle und ausgelieferte Binaries sind gebunden. Jede geänderte Produktionsdatei erreicht mindestens 95 %. | 1–2 Tage |

Die Aufwände sind Engineering-Tage inklusive der unmittelbar erforderlichen
#273/#275-Grundlagen im Schreibpfad. Die Schätzung für After hat mittlere
Konfidenz und setzt einen kontrollierten Provider mit kausaler Zuordnung zur
ursprünglichen Request-Identität voraus. Die allgemeine Wiederherstellung aus
#276 folgt nach dem belegten lokalen Effektprotokoll. #271 behält seine
zusätzlichen Systembedingungen.

**Gate.** Die Provider-Route ist implementiert und verwendet `change_id` im
Mutationsergebnis und getrennten vollständigen Export. Die Abnahme prüft die
installierte Ausführung, Architekturtests und quellgebundene Coverage.
Rollback entfernt die Opt-in-Registrierung für neue Runs. Ein bereits
freigegebener Claim behält bei verlorenem Ergebnis den typisierten
Unsicherheitsstatus.

Der Consent-Teil ist als Komponente umgesetzt. `ProposalBatchBinding` bindet
die vollständige Invocation und die geordneten Requests an `ActionBinding`.
`dispatch_approved` prüft die unveränderte Approval-Revision und den aktuellen
Grant vor der Autorisierung aller Requests und erneut vor dem Senden. Der
MCP-Test `exact_session_consent_is_checked_before_authorization_and_again_before_the_first_effect`
prüft null Tool-Aufrufe bei falscher Schritt- oder Argumentbindung, geänderter
Autorität, Ablauf und Widerruf. Der gültige Fall sendet genau zwei Aufrufe.

## Reproduzierbare Abnahme

```bash
python3 tests/scripts/cognitive-test-host.py -- \
  cargo test -p gateway-daemon --test complete_before_sessions --locked
bash tests/scripts/check-architecture.sh
```

Die installierten Tests verwenden `cg-mcp` und `cg-local` mit PostgreSQL,
einem kontrollierten HTTP-Modell und einem Stdio-MCP-Peer mit registrierten
Zugangsdaten. Die Tests belegen die physischen Schreibaufrufe, die vollständigen
historischen Daten nach dem Neustart und den finalen Zielbeleg. Das lokale
Evidenzpaket unter `target/issue-274/` hält die Testprotokolle, die LLVM-Berichte
und die SHA-256-Bindungen der Quellen und ausgeführten Programme fest.
