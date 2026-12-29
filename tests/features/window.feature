# Run with `window: 1100x650`, a width neither browser opens at by itself.
Feature: the window of the config is the one the page sees

  Scenario: the first page has the width
    Given I am on "/profile"
    When I execute the script "return [innerWidth, matchMedia('(min-width: 1100px) and (max-width: 1100px)').matches].join()"
    Then variable "script_result" should be equal to "1100,true"

  Scenario: so has the page of the next scenario
    Given I am on "/profile"
    When I execute the script "return [innerWidth, matchMedia('(min-width: 1100px) and (max-width: 1100px)').matches].join()"
    Then variable "script_result" should be equal to "1100,true"

  Scenario: a screenshot shows the note that is on the page
    Given I am on "/profile"
    When I take a screenshot
    And I take a screenshot
    And I show a note:
      """
      Rewritten by the nightly job
      """
    And I take a screenshot
