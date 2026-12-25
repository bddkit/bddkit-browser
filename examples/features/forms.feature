Feature: every kind of form control

  Scenario: select, checkbox, textarea and a file input
    Given I am on "/profile"
    When I select "Latvia" from "Country"
    And I check "Newsletter"
    And I fill in "About you" with "Tester at large"
    # The plugin and the browser must both see the path, also when the browser runs in a container.
    # /etc/hosts exists on both, on Unix only: change the path on Windows. The form does not upload it.
    And I attach the file "/etc/hosts" to "Avatar"
    Then the "[data-test=avatar-name]" element should contain "hosts"
    And the "country" field should contain "lv"
    And the "Newsletter" checkbox should be checked
    And the "bio" field should contain "Tester at large"
    When I uncheck "Newsletter"
    Then the "Newsletter" checkbox should be unchecked
    When I read the "placeholder" attribute of "#bio" as "hint"
    Then variable "hint" should be equal to "A line or two"
    When I check "Newsletter"
    And I press "Save"
    Then the "[data-test=summary]" element should contain "country=lv newsletter=yes bio=Tester at large"

  # Its own scenario: tests/e2e leaves it out on Obscura, which runs no script step yet.
  @script
  Scenario: what a script returns is a variable
    Given I am on "/profile"
    When I execute the script "return document.title"
    Then variable "script_result" should be equal to "Profile — bddkit demo"
