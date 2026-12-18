Feature: on-page notes explain what the video cannot show

  Scenario: a note over a button does not block the click
    Given I am on "/profile"
    When I execute the script "return Math.round(document.querySelector('button[type=submit]').getBoundingClientRect().left)"
    And set variable "left" to "<<script_result>>"
    And I execute the script "return Math.round(document.querySelector('button[type=submit]').getBoundingClientRect().top)"
    And set variable "top" to "<<script_result>>"
    And I show a note at <<left>>,<<top>>:
      """
      The nightly job has just rewritten last month's balances.
      """
    And I press "Save"
    Then the "[data-test=summary]" element should be visible

  Scenario: the note is drawn but is not page content
    Given I am on "/profile"
    When I show a note:
      """
      Historical data rewritten in the database
      """
    And I take a screenshot
    Then the page should not contain "Historical data rewritten"
    When I execute the script "return String(document.querySelector('[data-bddkit-note]').shadowRoot === null)"
    Then variable "script_result" should be equal to "true"

  Scenario: a new note replaces the old one and a hidden note is gone
    Given I am on "/profile"
    When I show a note:
      """
      first
      """
    And I show a note at 80,150 for 5 seconds:
      """
      second
      """
    And I execute the script "return document.querySelectorAll('[data-bddkit-note]').length"
    Then variable "script_result" should be equal to "1"
    When I hide the note
    And I execute the script "return document.querySelectorAll('[data-bddkit-note]').length"
    Then variable "script_result" should be equal to "0"

  Scenario: going to another page removes the note
    Given I am on "/profile"
    When I show a note:
      """
      Only for this page
      """
    And I am on "/login"
    And I execute the script "return document.querySelectorAll('[data-bddkit-note]').length"
    Then variable "script_result" should be equal to "0"

  Scenario Outline: the auto backing contrasts with the page under the note
    Given I am on "/profile"
    When I execute the script "document.documentElement.style.background = '<page>'; document.body.style.background = '<page>'"
    And I show a note at 300,300:
      """
      Historical data rewritten in the database
      """
    And I execute the script "return document.querySelector('[data-bddkit-note]').getAttribute('data-bddkit-note')"
    Then variable "script_result" should be equal to "<choice>"

    Examples:
      | page  | choice          |
      | white | #ffffff\|#1a1a1a |
      | black | #000000\|#f5f5f5 |
      | transparent | #ffffff\|#1a1a1a |
      | oklch(0.985 0.002 247) | #ffffff\|#1a1a1a |
      | rgba(0, 0, 0, 0.04) | #ffffff\|#1a1a1a |
      | color-mix(in srgb, black 90%, white) | #000000\|#f5f5f5 |
