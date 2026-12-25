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

  @no-element
  Scenario: an attribute of an element that is not there
    Given I am on "/login"
    When I read the "data-id" attribute of "#nope" as "x"

  @no-attribute
  Scenario: an attribute the element does not have
    Given I am on "/login"
    When I read the "data-nope" attribute of "xpath=//h1" as "x"

  @bad-xpath
  Scenario: an XPath that does not parse
    Given I am on "/login"
    When I read the "href" attribute of "xpath=//a[" as "x"

  @xpath-attribute
  Scenario: an XPath that finds an attribute
    Given I am on "/login"
    When I read the "name" attribute of "xpath=//input/@name" as "x"

  @bad-css
  Scenario: a CSS selector that does not parse
    Given I am on "/login"
    When I read the "href" attribute of "a[" as "x"

  @no-dump
  Scenario: the dump of an element that is not there
    Given I am on "/login"
    Then I dump the DOM of "#nope"
