Feature: failures on purpose, one scenario for each step that can fail on Obscura

  @step0
  Scenario: an address nothing listens on
    Given I am on "http://127.0.0.1:1/"

  @step15
  Scenario: the wrong URL
    Given I am on "/login"
    Then I should be on "/elsewhere"

  @step16
  Scenario: the wrong title
    Given I am on "/login"
    Then the page title should be "Sign out"

  @step17
  Scenario: text that is not on the page
    Given I am on "/login"
    Then the page should contain "No such words"

  @step18
  Scenario: text that is on the page
    Given I am on "/login"
    Then the page should not contain "Sign in"

  @no-element
  Scenario: an attribute of an element that is not there
    Given I am on "/login"
    When I read the "data-id" attribute of "#nope" as "x"

  @no-attribute
  Scenario: an attribute the element does not have
    Given I am on "/login"
    When I read the "data-nope" attribute of "xpath=//h1" as "x"

  @bad-xpath
  Scenario: an XPath that does not parse
    Given I am on "/login"
    When I read the "href" attribute of "xpath=//a[" as "x"

  @xpath-attribute
  Scenario: an XPath that finds an attribute
    Given I am on "/login"
    When I read the "name" attribute of "xpath=//input/@name" as "x"

  @bad-css
  Scenario: a CSS selector that does not parse
    Given I am on "/login"
    When I read the "href" attribute of "a[" as "x"

  @no-dump
  Scenario: the dump of an element that is not there
    Given I am on "/login"
    Then I dump the DOM of "#nope"

  @transformed
  Scenario: transformed text that is on the page
    Given I am on "/read"
    Then the page should not contain "SIGN IN"

  @step12
  Scenario: the text of an element that is not there
    Given I am on "/read"
    When I read the "#nope" element text as "x"

  @step19
  Scenario: text of an element that is not displayed
    Given I am on "/read"
    Then the "#secret" element should contain "SECRET"

  @step20
  Scenario: transformed text that is in the element
    Given I am on "/read"
    Then the "#upper" element should not contain "SIGN IN"

  @step21
  Scenario: the content of a collapsed panel
    Given I am on "/read"
    Then the "#collapsed" element should be visible

  @step22
  Scenario: a link beside an image
    Given I am on "/read"
    Then the "#beside-image" element should not be visible

  @step23
  Scenario: the value in the attribute only
    Given I am on "/read"
    Then the "Name" field should contain "from the attribute"

  @step24
  Scenario: a checkbox unticked by the page
    Given I am on "/read"
    Then the "Terms" checkbox should be checked

  @step25
  Scenario: a checkbox ticked by the page
    Given I am on "/read"
    Then the "News" checkbox should be unchecked

  @shadow-gone
  Scenario: the shadow tree of a host that is not displayed
    Given I am on "/read?gone"
    Then the "#shadow-gone" element should contain "SECRET"

  @step2
  Scenario: a link without a box under a banner
    Given I am on "/click"
    When I follow "Boxless under the banner"

  @step3
  Scenario: a button under a banner
    Given I am on "/click"
    When I press "Under the banner"

  @step4
  Scenario: an element without a size
    Given I am on "/click"
    When I click on "#zero"

  @step7
  Scenario: ticking a hidden checkbox
    Given I am on "/click"
    When I check "hidden-box"

  @step8
  Scenario: unticking a hidden checkbox
    Given I am on "/click"
    When I uncheck "hidden-ticked"

  @not-shown
  Scenario: a button that is not displayed
    Given I am on "/click"
    When I press "Not shown"

  @no-link
  Scenario: a link that is not there
    Given I am on "/click"
    When I follow "Nowhere"

  @no-button
  Scenario: a button that is not there
    Given I am on "/click"
    When I press "Nothing"

  @no-field
  Scenario: a field that is not there
    Given I am on "/click"
    When I check "Nobody"

  @modal
  Scenario: a link behind a modal dialog
    Given I am on "/click?dialog"
    When I follow "Plain link"

  @inert
  Scenario: a button in an inert form
    Given I am on "/click?inert"
    When I press "Send form"

  @fill-disabled
  Scenario: a disabled field
    Given I am on "/fill"
    When I fill in "disabled" with "x"

  @fill-fieldset
  Scenario: a field of a disabled fieldset
    Given I am on "/fill"
    When I fill in "in-fieldset" with "x"

  @fill-readonly
  Scenario: a read-only field
    Given I am on "/fill"
    When I fill in "read-only" with "x"

  @fill-hidden
  Scenario: a hidden field
    Given I am on "/fill"
    When I fill in "hidden-field" with "x"

  @fill-checkbox
  Scenario: a checkbox filled in
    Given I am on "/fill"
    When I fill in "box" with "x"

  @fill-editable
  Scenario: a contenteditable
    Given I am on "/fill"
    When I fill in "#rich" with "x"

  @no-option
  Scenario: an option that is not there
    Given I am on "/fill"
    When I select "Nope" from "options"

  @option-disabled
  Scenario: a disabled option
    Given I am on "/fill"
    When I select "Off" from "options"

  @group-disabled
  Scenario: an option of a disabled group
    Given I am on "/fill"
    When I select "Grouped" from "options"

  @select-disabled
  Scenario: a disabled select
    Given I am on "/fill"
    When I select "Two" from "disabled-select"

  @select-hidden
  Scenario: a hidden select
    Given I am on "/fill"
    When I select "Two" from "hidden-select"

  @not-a-file
  Scenario: a file attached to a text field
    Given I am on "/fill"
    When I attach the file "/etc/hosts" to "keys"
