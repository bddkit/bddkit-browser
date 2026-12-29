Feature: what a script returns is the same on every browser

  Background:
    Given I am on "/profile"

  Scenario: a script is a function body run on the window
    When I execute the script "return [this === window, arguments.length].join()"
    Then variable "script_result" should be equal to "true,0"

  Scenario: a string is stored as it is and the rest as JSON
    When I execute the script "return 'plain text'"
    Then variable "script_result" should be equal to "plain text"
    When I execute the script "return 1"
    Then variable "script_result" should be equal to "1"
    When I execute the script "return false"
    Then variable "script_result" should be equal to "false"
    When I execute the script:
      """
      const list = document.querySelectorAll('.no-such-thing');
      return { title: document.title, numbers: [1, 2.5], nested: { list } };
      """
    Then variable "script_result" should equal JSON:
      """
      { "title": "Profile — bddkit demo", "numbers": [1, 2.5], "nested": { "list": [] } }
      """

  Scenario: nothing is stored for a value JSON has no word for
    When I execute the script "return 'before'"
    And I execute the script "return null"
    Then variable "script_result" should be empty
    When I execute the script "return"
    Then variable "script_result" should be empty
    When I execute the script "return NaN"
    Then variable "script_result" should be empty
    When I execute the script "return -Infinity"
    Then variable "script_result" should be empty

  Scenario: a promise is awaited
    When I execute the script "return new Promise(done => setTimeout(() => done('later'), 200))"
    Then variable "script_result" should be equal to "later"
    # A comment on the last line must not swallow what follows the script.
    When I execute the script "return 'commented' // the end"
    Then variable "script_result" should be equal to "commented"

  Scenario: a note for a time is gone when the time is up
    When I show a note for 3 seconds:
      """
      Gone in three seconds
      """
    And I execute the script "return document.querySelectorAll('[data-bddkit-note]').length"
    Then variable "script_result" should be equal to "1"
    When I execute the script "return new Promise(done => setTimeout(done, 3500))"
    And I execute the script "return document.querySelectorAll('[data-bddkit-note]').length"
    Then variable "script_result" should be equal to "0"
