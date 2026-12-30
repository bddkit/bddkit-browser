Feature: what is no error of the page

  Scenario Outline: nothing in the console to fail on
    Given I am on "/errors/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#mark" element should contain "ran"
    And the browser console should have no errors
    When I dump the browser console

    Examples:
      | case       |
      | caught     |
      | prevented  |
      | warn       |
      | image-404  |
      | script-404 |
