# EPIC08-271-PROFILE

## Vorfall und Basis

Die archivierte Vorprüfung für #271 am 19. Dezember 2026 meldete für
`cognitive-gateway-prod.main` eine gültige Admission und
`mutations_enabled:false`. Der ausgewählten Pi-Admission fehlt der
Session-Abschnitt. In den geprüften Quellständen leitet `cg-local --check`
seine Anzeige aus der Session-v2-Freigabe ab. Die historische
Zuordnung des installierten Binarys zu einem Build-Commit fehlt.
Die RCA bleibt für den historischen Build ergebnisoffen. Siehe
[CLI-Prüfung](../../crates/gateway-daemon/src/bin/cg-local.rs#L114)
und [Admission](../../crates/gateway-daemon/src/codex_workspace.rs#L500).

## Lösung und Freigabegrenze

Der vorangegangene Three-Amigos-Review empfahl einen separaten
Qualifikations-Scope und einen Provider, der authentifizierte Issue-Aufnahme,
vollständigen Before-Export, exakt freigegebene Änderung und unabhängig
verifizierten After-Export verbindet. Als Test-Repository hat der Nutzer
`MatthiasBurger-Coder/migrationssystem` benannt. Für den Git-Pfad ist
`refs/heads/cg-epic08-qualification` der vorgeschlagene Test-Ref.
Issue #307 in Cognitive-Gateway ist die authentifizierte Lesequelle.
Der gewöhnliche GitHub-Issue-Read erfüllt den kombinierten Providervertrag
allein noch nicht. Siehe
[Session-Profil](../shared-session-implementation.md#issue-backed-clarification-and-approved-procedures)
und [Operator-Qualifikation](../issue-279-acceptance.md#operator-qualification).

Die bestehende Lösungsauswahl ist eine Planung. Gate 1 bleibt für eine
Reparatur des historischen Profils offen, solange dessen Build-Provenienz fehlt.
Für die Vorbereitung eines Nachfolgekandidaten fehlen weiterhin der
kandidatsgebundene Providervertrag und die konkret freigegebenen
Zustandswechsel. Eine erneute Lösungsauswahl oder Abschlussprüfung fand in
diesem Schritt nicht statt.

## Prüfungen und nächste Voraussetzungen

| ID | Beobachtung oder Abnahme |
| --- | --- |
| T1 | Authentifizierte GitHub-Leseprüfung bestätigte ein aktives, privates, nicht leeres Repository und Administratorzugriff des verwendeten Kontos. `refs/heads/main` zeigte zum Prüfzeitpunkt auf `c17773e7d193fcea1fa82f47b38afbf28a51c14e`. |
| T2 | Beim vorgeschlagenen Test-Ref ergab die Abfrage keine Treffer. GitHub meldete null Actions-Workflows. Die Rulesets-Abfrage wurde mit HTTP 403 abgewiesen. Branch-Regeln und die Berechtigung der späteren Provider-Identität sind damit nicht belegt. |
| T3a | `PASS / LIVE COMPONENT`. Der lesende Pilot hat #307 über das MCP-Binary aus dem sauberen Stand `a218c184139f84ce2d7c33b5c53c89aa4a341755` sequenzgebunden mit dem beobachteten Initialisierungsstand von `migrationssystem` erfasst. Das MCP-Branch-Ergebnis stimmte mit zwei unabhängigen Abfragen des exakten Base-Refs überein. In lokalen Negativprüfungen wurden ein abweichender Commit, ein zwischenzeitlich geänderter Stand und ein bereits vorhandener Test-Ref abgelehnt. Beleg im lokalen Prüfverzeichnis `Cognitive-Gateway-hard01/target/307-verification/migrationssystem-readonly-pilot.json`. |
| T3b | `BLOCKED`. Die beobachtete Initialisierungsbasis ist `refs/heads/main`. Der vorgesehene Test-Ref fehlt. Der kombinierte Session-Kandidat muss Issue-Aufnahme und tatsächlichen Test-Ref im registrierten atomaren Root-Export binden. Die zwei getrennten Zugriffe im Pilot belegen einen stabil beobachteten Stand, während die atomare Export-Semantik erst auf dem registrierten Provider zu prüfen ist. |
| T4 | `BLOCKED`. Vor dem Schreibpilot sind Ref-Anlage, erwarteter Altstand, genau festgelegte Änderung und separat zu prüfende Wiederherstellung zu autorisieren. Der Provider muss jeweils einen frischen und unabhängigen Readback mit der bestätigten Änderungsidentität ermöglichen. |
| T5 | `NOT_RUN`. Der Folgelauf muss die separat freigegebene Procedure mit frischer Evidence nutzen. Der Operator prüft die kandidatsgebundenen Nachweise zu allen 14 Kriterien und die vollständige Quality-Evidenz. |

Im ersten Lese-Pilot wurde der Test-Ref noch nicht angelegt.

## Registrierte Before-Erfassung

Nach der Freigabe zur Umsetzung wurde
`refs/heads/cg-epic08-qualification` in
`MatthiasBurger-Coder/migrationssystem` am vorab geprüften Commit
`c17773e7d193fcea1fa82f47b38afbf28a51c14e` angelegt. Eine nachgelagerte
authentifizierte GET-Abfrage bestätigte den Ref und denselben Commit.

| ID | Ergebnis |
| --- | --- |
| T3c | `PASS / REGISTERED_BEFORE_PILOT`. Ein isoliertes `cg-mcp` mit eigener PostgreSQL-Journalinstanz erfasste den zugelassenen Before-Export. Der Read-only-Pilotprovider las #307 und den tatsächlichen Test-Ref authentifiziert. Die Session speicherte genau eine Root-Akquisition mit Issue-Revision, Payload-Digest und Git-Commit in `complete_before`. Anschließend meldete sie `pending_clarification`. |
| T3d | `PASS`. Ein absichtlich abweichender erwarteter Git-Commit wurde abgelehnt. Das Journal enthielt weder einen neuen Before-Datensatz noch eine Effektfreigabe. |
| T4 | `BLOCKED`. Der Branch ist initialisiert. Der Anbieter im Pilot kann keine Mutation ausführen. Für einen freigegebenen Session-Effekt fehlen der schreibfähige Provider-Vertrag und der unabhängige After-Nachweis. Der Test-Branch wurde nach der Before-Erfassung unverändert am Initialisierungscommit zurückgelesen. |

Die beiden Läufe und ihr Prototyp liegen unter
`Cognitive-Gateway-hard01/target/307-verification/migrationssystem-session-before.json`,
`migrationssystem-session-before-negative.json` und
`migrationssystem-session-before.py`. Sie verwenden aktive Upstream-Daten
im isolierten, teilweise synthetisch aufgebauten Session-Profil. Der
verwendete Runtime-Arbeitsstand ist lokal verändert. Der Versuch belegt die
registrierte Before-Erfassung im Pilot und keine atomare Transaktion
zwischen GitHub-Issue und Git-Ref. Consent, Effekt, After, Prozedur-Folgelauf
und Live-Systemqualifikation stehen aus.

Disposition `BLOCKED` für die Live-Systemqualifikation. Zuständig für den
nächsten Freigabepunkt sind Provider-Verantwortliche und die zuständige
Operator-Autorität.

## Live-Effekt im isolierten Qualifikationsprofil

Der Nutzer hat drei eng begrenzte Zustandswechsel für
`MatthiasBurger-Coder/migrationssystem:cg-epic08-qualification` freigegeben.
Sie betreffen ausschließlich `.cg-qualification/epic08-271.json`: anlegen,
per Folgecommit entfernen und in einer späteren Session erneut anlegen.
Die Freigabe der aus dem ersten Lauf abgeleiteten Procedure wird separat
an Version und Digest gebunden.

Ein erster GitHub-Dispatch erhielt keinen bestätigten Commit und endete
als `outcome_unknown`. Der anschließende Read zeigte den ursprünglichen
Commit und eine fehlende Markerdatei. Das Live-GraphQL-Schema bestätigte
`CommittableBranch.branchName` als Eingabefeld. Nach der Korrektur lief eine
neue Session mit eigenem Consent. Sie bestätigte den Commit
`b5152c612e13fa2ce7e078144acd5151d8aa1b4a` und verifizierte Marker und
Commit über den separaten After-Readback. Der Pilot verwendet weiterhin
das isolierte Session-Profil mit einem kontrollierten Proposal-Anbieter.
Beleg: `Cognitive-Gateway-hard01/target/307-verification/migrationssystem-session-effects.json`.

Der erste bestätigte Commit hat genau die vereinbarte Datei angelegt und
den Initialisierungscommit als einzigen Parent. `procedure-1` Version 1
hat den Digest
`9b03c152d957bf9f28b5508760a2af84a940a08f5f3b4df74524882a3fb52a1b`.
Die getrennte Freigabe wurde nach dem ersten verifizierten Effekt angefordert.
Der private Prüfstand wurde
ohne GitHub-Zugangsdaten oder Datenbank-Verbindungsdatei gesichert und
das abgeschlossene erste Session-Journal auf einer neuen kurzlebigen
PostgreSQL-Instanz ohne Provider-Dispatch erfolgreich wiederhergestellt.

## Freigegebener Procedure-Folgelauf

Der Nutzer hat die oben genannte Procedure-Version explizit bestätigt. Der
wiederhergestellte Prüfstand hat den genehmigten Reset als eigenen Folgecommit
`79c3ab7b471c352fa8a808cb5a6aa377f6b2c20e` ausgeführt. Die zweite Session
erhielt eine eigene Freigabe und führte die Procedure aus. Der unabhängige
After-Readback bestätigte Commit `1022afca320f66aa43076106edb006740cc05180`
und den Marker der zweiten Ausführung. Das Effect-Evidence referenziert
`procedure-1` Version 1 mit dem freigegebenen Digest. Referenz- und
Folgesession besitzen unterschiedliche Run- und Dispatch-IDs.

Eine separate GitHub-Abfrage prüfte den Branch-Stand und die drei direkten
Folgecommits. Sie änderten jeweils ausschließlich
`.cg-qualification/epic08-271.json` in der Reihenfolge Anlegen, Entfernen,
Anlegen. Belege: `migrationssystem-session-effects.json` und
`migrationssystem-git-chain-verification.json` im lokalen Prüfverzeichnis
`Cognitive-Gateway-hard01/target/307-verification/`.

Der Live-Effekt mit Procedure-Folgelauf ist auf diesem isolierten Profil
belegt. Die Release-Qualifikation für #271 erfordert einen sauberen
Release-Kandidaten, dessen installierte Profile und die vollständige,
kandidatsgebundene Evidence-Matrix.
