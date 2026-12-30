Feature: the redirects Obscura leaves no trace of

  # Chrome records a 303 for the POST and sends the GET after it.
  Scenario: a form redirected to its own address keeps the final status
    Given I am on "/network/self"
    When I press "Send to itself"
    Then the browser should have sent a "POST" request to "/network/self"
    And the last request to "/network/self" should have status "200"

  Scenario: a redirected image keeps the final status
    Given I am on "/network"
    When I press "Load image"
    And I expect the next assertion to pass within "5" seconds
    Then the page should contain "loaded"
    And the browser should have sent a "GET" request to "/network/old.svg"
    And the last request to "/network/old.svg" should have status "200"
