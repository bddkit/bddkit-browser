Feature: scenarios that pass on Obscura though the application is broken

  # One tag for each row of the first table of docs/obscura.md. Every scenario
  # asserts what Obscura does with a broken page, and fails on Chrome. One that
  # turns red here says that Obscura has changed: its row goes.

  @diff-websocket
  Scenario: a WebSocket to a dead address opens
    Given I am on "/differs/websocket"
    And I expect the next assertion to pass within "5" seconds
    Then the "#log" element should contain "connected"

  @diff-eventsource
  Scenario: a stream that answers 404 opens
    Given I am on "/differs/eventsource"
    And I expect the next assertion to pass within "5" seconds
    Then the "#log" element should contain "connected"

  @diff-constraints
  Scenario Outline: a form the browser should hold back is sent: <case>
    Given I am on "/differs/<case>"
    When I press "Send"
    Then the page should contain "The form arrived"

    Examples:
      | case            |
      | required        |
      | email           |
      | pattern         |
      | hidden-required |

  @diff-check-validity
  Scenario: a page that validates by script accepts an empty field
    Given I am on "/differs/validity"
    Then the "#log" element should contain "accepted"

  @diff-csp
  Scenario Outline: a Content-Security-Policy is not applied: <case>
    Given I am on "/differs/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#log" element should contain "<done>"

    Examples:
      | case        | done    |
      | csp-script  | ran     |
      | csp-image   | loaded  |
      | csp-connect | fetched |
      | csp-meta    | ran     |

  @diff-csp
  Scenario: a form the policy forbids is sent
    Given I am on "/differs/csp-form"
    When I press "Send"
    Then the page should contain "The form arrived"

  @diff-integrity
  Scenario: a script with a wrong integrity runs
    Given I am on "/differs/integrity"
    Then the "#log" element should contain "ran"

  @diff-mime
  Scenario Outline: a script served as text runs: <case>
    Given I am on "/differs/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#log" element should contain "ran"

    Examples:
      | case        |
      | nosniff     |
      | module-type |

  @diff-frame-options
  Scenario: a page that forbids framing is framed
    Given I am on "/differs/frame-options"
    And I expect the next assertion to pass within "5" seconds
    Then the "#log" element should contain "framed"

  @diff-sandbox
  Scenario: a sandboxed frame runs its scripts
    Given I am on "/differs/sandbox"
    And I expect the next assertion to pass within "5" seconds
    Then the "#log" element should contain "framed"

  @diff-popover
  Scenario: a popover that was never opened is visible
    Given I am on "/differs/popover"
    Then the "#menu" element should be visible
    And the page should contain "The menu is open"

  @diff-hidden-content
  Scenario Outline: a button in hidden content is clicked: <case>
    Given I am on "/differs/<case>"
    When I click on "#words"
    Then the "#log" element should contain "clicked"

    Examples:
      | case               |
      | until-found        |
      | content-visibility |

  @diff-collapse
  Scenario: collapsed text is visible
    Given I am on "/differs/collapse"
    Then the "#words" element should be visible

  @diff-collapse
  Scenario: collapsed text is page text
    Given I am on "/differs/collapse"
    Then the page should contain "Folded away"

  # The attribute proves that the element is there.
  @diff-svg-area
  Scenario Outline: a shape on the screen is not displayed: <case>
    Given I am on "/differs/<case>"
    When I read the "id" attribute of "#part" as "id"
    Then the "#part" element should not be visible

    Examples:
      | case |
      | svg  |
      | area |

  @diff-contents
  Scenario: an element without a box is clicked
    Given I am on "/differs/contents"
    When I click on "#go"
    Then the "#log" element should contain "clicked"

  @diff-modals
  Scenario: the lower of two modal dialogs takes a click
    Given I am on "/differs/modals"
    When I press "Lower"
    Then the "#log" element should contain "clicked"

  @diff-modals
  Scenario: a modal dialog in a shadow root blocks nothing
    Given I am on "/differs/shadow-modal"
    When I press "Behind"
    Then the "#log" element should contain "clicked"

  @diff-custom-element
  Scenario: a click on a custom element misses the button inside it
    Given I am on "/differs/custom-element"
    When I click on "my-box"
    Then the "#log" element should contain "host"
    And the "#log" element should not contain "clicked"

  @diff-maxlength
  Scenario: maxlength is not enforced
    Given I am on "/differs/maxlength"
    When I fill in "code" with "abcdef"
    Then the "code" field should contain "abcdef"

  @diff-typed-fields
  Scenario Outline: a <field> field takes any text
    Given I am on "/differs/typed"
    When I fill in "<field>" with "junk"
    Then the "<field>" field should contain "junk"

    Examples:
      | field  |
      | number |
      | date   |
      | time   |

  @diff-inert
  Scenario: a field of an inert form takes text
    Given I am on "/differs/inert"
    When I fill in "q" with "x"
    Then the "q" field should contain "x"

  @diff-enter
  Scenario: Enter submits a form of two fields without a button
    Given I am on "/differs/enter"
    When I read the "data-enter" attribute of "#keys" as "line"
    And I fill in "second" with "<<line>>"
    Then the page should contain "The form arrived"

  @diff-details
  Scenario: two panels of one group are open together
    Given I am on "/differs/details"
    When I click on "#second"
    Then the page should contain "Second panel"
    And the "#first" element should be visible

  @diff-blank-target
  Scenario Outline: target=_blank opens in the same tab: <case>
    Given I am on "/differs/<case>"
    When I <open> "Open apart"
    Then I should be on "/differs/target"

    Examples:
      | case       | open   |
      | blank-link | follow |
      | blank-form | press  |

  @diff-failed-navigation
  Scenario: a click to a dead address leaves the old page
    Given I am on "/differs/dead-link"
    When I follow "Leave"
    Then the page should contain "Still here"

  # The request proves that the click tried to leave.
  @diff-failed-navigation
  Scenario Outline: a click to a failing page leaves the old page: <case>
    Given I am on "/differs/<case>"
    When I follow "Leave"
    Then the browser should have sent a "GET" request to "<path>"
    And the page should contain "Still here"

    Examples:
      | case           | path                |
      | forbidden-link | /differs.status/403 |
      | error-link     | /differs.status/500 |
      | loop-link      | /differs.loop       |

  @diff-service-worker
  Scenario: a service worker that does not exist registers
    Given I am on "/differs/worker"
    And I expect the next assertion to pass within "5" seconds
    Then the "#log" element should contain "registered"

  @diff-permissions
  Scenario Outline: a permission nobody gave is granted: <case>
    Given I am on "/differs/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#log" element should contain "<done>"

    Examples:
      | case            | done   |
      | location        | located |
      | clipboard-write | copied |
      | clipboard-read  | read[] |
