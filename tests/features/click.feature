Feature: a click and a checkbox reach the element a user would reach, on every browser

  Background:
    Given I am on "/click"

  Scenario: a link
    When I follow "Plain link"
    Then I should be on "/login?via=link"

  Scenario: a submit button
    When I press "Send form"
    Then I should be on "/login?via=form"

  Scenario: a page that takes a second to answer
    When I follow "Slow page"
    Then I should be on "/slow"
    And the page should contain "Arrived at last"

  Scenario Outline: a click on <log>
    When I click on "<selector>"
    Then the "#log" element should contain "<log>"
    And the "#log" element should not contain "decoy"

    Examples:
      | selector | log |
      | [data-log=wrap-words] | wrap-words |
      | [data-log=wrap-break] | wrap-break |
      | [data-log=wrap-nested] | wrap-nested |
      | [data-log=wrap-struck] | wrap-struck |
      | #around-image | around-image |
      | [data-log=beside-image] | beside-image |
      | [data-log=icon-link] | icon-link |
      | [data-log=scrolled] | scrolled |
      | [data-log=below] | below |
      | [data-log=beside-below] | beside-below |
      | [data-log=fieldset-link] | fieldset-link |

  Scenario: a link by the alt of its image, and a link beside an image by its text
    When I follow "Picture link"
    And I follow "Beside image"
    Then the "#log" element should contain "around-image beside-image"

  Scenario: the style given for a click is taken back
    When I follow "Beside image"
    And I follow "Styled beside image"
    Then the "a[data-log=beside-image]:not([style])" element should be visible
    And the "a[data-log=styled][style*=green]:not([style*=inline])" element should be visible

  Scenario: the old priority comes back beside what the handler wrote
    When I follow "Keeps its priority"
    Then the "a#important[style*='inline !important'][style*='red']:not([style*='inline-block'])" element should be visible

  Scenario: a link without a box that leaves the page
    When I follow "Boxless to sign in"
    Then I should be on "/login?via=boxless"

  Scenario: a button in a modal dialog
    Given I am on "/click?dialog"
    When I press "In the dialog"
    Then the "#log" element should contain "in-dialog"

  Scenario: what the page's handler did to the style stays
    When I follow "Hides itself"
    Then the "#log" element should contain "vanishing"
    And the "#vanishing" element should not be visible

  Scenario: a checkbox
    When I check "bare"
    Then the "bare" checkbox should be checked
    And the "decoy-box" checkbox should be unchecked
    When I check "bare"
    Then the "bare" checkbox should be checked
    When I uncheck "ticked"
    Then the "ticked" checkbox should be unchecked
    And the "ticked-decoy" checkbox should be unchecked
    When I uncheck "ticked"
    Then the "ticked" checkbox should be unchecked

  Scenario: a checkbox inside its label
    When I check "agree"
    Then the "agree" checkbox should be checked
    When I uncheck "agree"
    Then the "agree" checkbox should be unchecked

  Scenario: the label of a checkbox
    When I click on "#agree-label"
    Then the "agree" checkbox should be checked

  Scenario: a transparent checkbox
    When I check "faded"
    Then the "faded" checkbox should be checked

  Scenario: a disabled button runs no handler
    When I press "Switched off"
    And I click on "#inner"
    And I press "In a switched off set"
    And I press "Below the fold"
    Then I read the "#log" element text as "log"
    And variable "log" should match "^log: below$"
