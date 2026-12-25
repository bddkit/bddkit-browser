Feature: open, read, reload and dump a page on every browser

  Scenario: open, read, reload and dump a page
    Given I am on "/"
    Then I should be on "/login"
    And the page title should be "Sign in — bddkit demo"
    And the page should contain "Any e-mail with the password secret signs in."
    And the page should not contain "Wrong e-mail or password"
    When I am on "/login?error=1"
    Then I should be on "/login?error=1"
    And the page should contain "Wrong e-mail or password"
    When I reload the page
    Then I should be on "/login?error=1"
    And the page should contain "Wrong e-mail or password"
    And I dump the DOM

  Scenario: the next scenario starts on an empty page
    Then I should be on "about:blank"
