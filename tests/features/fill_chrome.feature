Feature: what Chrome alone takes as typed

  Scenario: a date is typed in the order of the browser's locale
    Given I am on "/fill"
    When I fill in "date" with "12252026"
    Then the "date" field should contain "2026-12-25"
