Feature: caches, service workers and opened tabs go with the scenario

  Scenario: stores everything a real engine has and opens a tab
    Given I am on "/storage?store"
    And I expect the next assertion to pass within "5" seconds
    Then the "[data-test=state]" element should contain "caches=app workers=1"
    When I press "Open a tab"

  # The tab reports ten times a second while it lives; two slow pages give it two seconds to be heard.
  Scenario: the tab is gone
    Given I am on "/slow"
    And I am on "/slow"
    Then the browser console should have no errors
