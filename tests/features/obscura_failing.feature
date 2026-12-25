Feature: failures on purpose, one scenario for each step that can fail on Obscura

  @step0
  Scenario: an address nothing listens on
    Given I am on "http://127.0.0.1:1/"

  @step15
  Scenario: the wrong URL
    Given I am on "/login"
    Then I should be on "/elsewhere"

  @step16
  Scenario: the wrong title
    Given I am on "/login"
    Then the page title should be "Sign out"

  @step17
  Scenario: text that is not on the page
    Given I am on "/login"
    Then the page should contain "No such words"

  @step18
  Scenario: text that is on the page
    Given I am on "/login"
    Then the page should not contain "Sign in"
