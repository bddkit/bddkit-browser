Feature: capitalized text on Obscura reads as on Chrome 159

  # Not on both browsers: what stays lowercase depends on the version of Chrome.
  Scenario: an apostrophe starts no word, and only Latin letters are capitalized, and "_" opens a word
    Given I am on "/read"
    When I read the "#versions" element text as "text"
    Then variable "text" should match "^O'neil снова _New$"
