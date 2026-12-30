Feature: where Obscura differs from Chrome in filling a form

  Background:
    Given I am on "/fill"

  Scenario: a date is typed as the field holds it
    When I fill in "date" with "2026-12-25"
    Then the "date" field should contain "2026-12-25"

  @diff-change-on-blur
  Scenario: a second change for what is typed after an Enter, and none after a last one
    When I read the "data-two" attribute of "#source" as "two"
    And I fill in "chat" with "<<two>>"
    Then the "#chat-out" element should contain "change[ab] submit change[abcd]"
    When I read the "data-enter" attribute of "#source" as "line"
    And I fill in "chat" with "<<line>>"
    Then the "#chat-out" element should contain "change[abcd] change[ann] submit"
    And the "#chat-out" element should not contain "submit change[ann]"

  @diff-change-on-blur
  Scenario: a textarea and a change field send change without losing focus
    When I fill in "changed" with "Ada"
    Then the "#changed-out" element should contain "change[Ada]"
    When I fill in "changed" with ""
    Then the "#changed-out" element should contain "change[Ada] change[]"

  Scenario: an option chosen again stays chosen
    When I select "B" from "many"
    And I select "B" from "many"
    Then the "#many-out" element should contain "chosen[B]"

  # WebDriver's clear goes through the setter a framework put on the field, so
  # on Chrome the state of such a field stays old.
  @diff-tracked-field
  Scenario Outline: a tracked field hears that it was emptied: <field>
    When I fill in "<field>" with ""
    Then the "#<field>-out" element should contain "state[]"
    And the "<field>" field should contain ""

    Examples:
      | field        |
      | tracked      |
      | tracked-area |

  Scenario: a select sends input and change, and nothing for the same choice
    When I select "g" from "colour"
    And I select "g" from "colour"
    Then the "#colour-out" element should contain "input[g] change[g]"
    And the "#colour-out" element should not contain "change[g] input"
