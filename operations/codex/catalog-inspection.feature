@process(catalog-inspection)
@process-version(1)
@cg-language(1)
Feature: Read-only catalog inspection
  Rule: Process
    Given state START is initial
    Given state END is terminal
    Given event architecture.boundary-validation
    Given activity boundary-validation requires capability architecture.boundary-validation
    Given event architecture.dependency-analysis
    Given activity dependency-analysis requires capability architecture.dependency-analysis
    Given event architecture.service-boundary-analysis
    Given activity service-boundary-analysis requires capability architecture.service-boundary-analysis
    Given event documentation.traceability-analysis
    Given activity traceability-analysis requires capability documentation.traceability-analysis
    Given event quality.test-strategy-analysis
    Given activity test-strategy-analysis requires capability quality.test-strategy-analysis
    Given event quality.verification-planning
    Given activity verification-planning requires capability quality.verification-planning
    Given event security.threat-analysis
    Given activity threat-analysis requires capability security.threat-analysis

    Scenario: boundary-validation
      Given process state START
      When event architecture.boundary-validation occurs
      Then transition to state END
      Then authorize activity boundary-validation
      Then complete process

    Scenario: dependency-analysis
      Given process state START
      When event architecture.dependency-analysis occurs
      Then transition to state END
      Then authorize activity dependency-analysis
      Then complete process

    Scenario: service-boundary-analysis
      Given process state START
      When event architecture.service-boundary-analysis occurs
      Then transition to state END
      Then authorize activity service-boundary-analysis
      Then complete process

    Scenario: traceability-analysis
      Given process state START
      When event documentation.traceability-analysis occurs
      Then transition to state END
      Then authorize activity traceability-analysis
      Then complete process

    Scenario: test-strategy-analysis
      Given process state START
      When event quality.test-strategy-analysis occurs
      Then transition to state END
      Then authorize activity test-strategy-analysis
      Then complete process

    Scenario: verification-planning
      Given process state START
      When event quality.verification-planning occurs
      Then transition to state END
      Then authorize activity verification-planning
      Then complete process

    Scenario: threat-analysis
      Given process state START
      When event security.threat-analysis occurs
      Then transition to state END
      Then authorize activity threat-analysis
      Then complete process
