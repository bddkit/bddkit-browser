Feature: what Obscura 0.3.0 does not report, though Chrome does

  # Each passes on a page that is broken. A scenario that turns red here says
  # that Obscura has started to report its failure.
  @diff-silent-listener
  Scenario Outline: a throw in a listener of a request, a reader or a signal
    Given I am on "/errors/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#mark" element should contain "ran"
    And the browser console should have no errors

    Examples:
      | case              |
      | xhr               |
      | file-reader       |
      | abort             |

  @diff-silent-observer
  Scenario Outline: a throw in the callback of an observer
    Given I am on "/errors/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#mark" element should contain "ran"
    And the browser console should have no errors

    Examples:
      | case              |
      | intersection      |
      | resize            |

  @diff-silent-module
  Scenario Outline: a module of the HTML that does not load
    Given I am on "/errors/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#mark" element should contain "ran"
    And the browser console should have no errors

    Examples:
      | case              |
      | module-syntax     |
      | module-export     |

  @diff-silent-iframe
  Scenario Outline: a script of an iframe that fails
    Given I am on "/errors/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#mark" element should contain "ran"
    And the browser console should have no errors

    Examples:
      | case              |
      | iframe-throw      |
      | iframe-syntax     |
      | iframe-src-throw  |
      | iframe-src-syntax |

  @diff-silent-replaced
  Scenario Outline: a throw on a page that replaced console.error
    Given I am on "/errors/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#mark" element should contain "ran"
    And the browser console should have no errors

    Examples:
      | case              |
      | silenced          |
      | silenced-listener |
