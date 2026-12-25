Feature: a form filled on any browser looks to the page like one a user filled

  Background:
    Given I am on "/fill"

  Scenario: a keyup handler sees every key and its code
    When I fill in "keys" with "ab1;"
    Then the "#keys-out" element should contain "seen[ab1;] a/65 b/66 1/49 ;/186"
    And the "#decoys" element should contain "decoys[]"

  # Chrome sends `change` when the field loses focus, hence the click.
  Scenario: a change handler
    When I fill in "changed" with "Ada"
    And I click on "h1"
    Then the "#changed-out" element should contain "change[Ada]"
    And the "#decoys" element should contain "decoys[]"

  Scenario: a field with an old value, a non-ASCII value, a number, a transparent field
    When I fill in "old" with "new"
    And I fill in "unicode" with "Zoë Ångström 日本"
    And I fill in "number" with "42.5"
    And I fill in "faded" with "still typed"
    Then the "old" field should contain "new"
    And the "unicode" field should contain "Zoë Ångström 日本"
    And the "number" field should contain "42.5"
    And the "faded" field should contain "still typed"
    And the "#decoys" element should contain "decoys[]"

  Scenario Outline: a field that tracks its value hears of <value> in <field>
    When I fill in "<field>" with "<value>"
    Then the "#<field>-out" element should contain "state[<value>]"
    And the "<field>" field should contain "<value>"
    And the "#decoys" element should contain "decoys[]"

    Examples:
      | field        | value |
      | tracked      | new   |
      | tracked-area | new   |

  Scenario: a textarea takes two lines
    When I read the "data-value" attribute of "#source" as "two"
    And I fill in "lines" with "<<two>>"
    And I click on "h1"
    Then the "#lines-out" element should contain "change[first|second]"
    And the "#decoys" element should contain "decoys[]"

  Scenario: a line break in an input submits the form
    When I read the "data-enter" attribute of "#source" as "line"
    And I fill in "sent" with "<<line>>"
    Then I should be on "/fill?sent=ann"

  Scenario: a field that leaves the page with its last character
    When I fill in "code" with "123456"
    Then I should be on "/fill?code=123456"

  Scenario: a textarea that submits on Enter
    When I read the "data-enter" attribute of "#source" as "line"
    And I fill in "ask" with "<<line>>"
    Then I should be on "/fill?asked=ann"

  Scenario: a field that drops the focus when it is emptied
    When I fill in "blurs" with "hello"
    Then the "blurs" field should contain "hello"
    And the "#decoys" element should contain "decoys[]"

  Scenario: the change comes before the Enter
    When I read the "data-two" attribute of "#source" as "two"
    And I fill in "chat" with "<<two>>"
    Then the "#chat-out" element should contain "change[ab] submit"
    And the "chat" field should contain "abcd"

  Scenario: a select by text and by value
    When I select "Green" from "colour"
    Then the "#colour-out" element should contain "change[g]"
    When I select "r" from "colour"
    Then the "#colour-out" element should contain "change[r]"
    When I select "r" from "colour"
    And I select "l" from "size"
    Then the "colour" field should contain "r"
    And the "size" field should contain "l"
    And the "#colour-out" element should not contain "change[r] change[r]"
    And the "#decoys" element should contain "decoys[]"

  Scenario: a select that tracks its value, and an option clicked
    When I select "B" from "tracked-select"
    Then the "#tracked-select-out" element should contain "state[B]"
    When I click on "#tracked-select option:nth-child(1)"
    Then the "#tracked-select-out" element should contain "state[A]"
    And the "#decoys" element should contain "decoys[]"

  Scenario: a select with several choices
    When I select "A" from "many"
    And I select "C" from "many"
    Then the "#many-out" element should contain "chosen[A C]"
    And the "#decoys" element should contain "decoys[]"

  Scenario: a select that leaves the page
    When I select "Go" from "jump"
    Then I should be on "/fill?jumped=go"

  Scenario: a file, and a file into a hidden input
    When I attach the file "/etc/hosts" to "file"
    And I attach the file "/etc/hosts" to "hidden-file"
    Then the "#file-out" element should contain "file[hosts]"
    And the "#hidden-file-out" element should contain "file[hosts]"
    And the "#decoys" element should contain "decoys[]"
