Feature: what a script returns on Obscura and not on Chrome

  Scenario: a function and a symbol store nothing
    Given I am on "/profile"
    When I execute the script "return () => 1"
    Then variable "script_result" should be empty
    When I execute the script "return Symbol('a')"
    Then variable "script_result" should be empty

  Scenario: the values JSON writes its own way
    Given I am on "/profile"
    When I execute the script "return { gone: undefined, at: new Date(0) }"
    Then variable "script_result" should equal JSON:
      """
      { "at": "1970-01-01T00:00:00.000Z" }
      """
