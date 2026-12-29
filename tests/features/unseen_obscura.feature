Feature: what Obscura 0.3.0 does not report, though Chrome does

  # Each passes on a page that is broken. A scenario that turns red here says
  # that Obscura has started to report its failure.
  Scenario Outline: a failure that stays invisible
    Given I am on "/errors/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#mark" element should contain "ran"
    And the browser console should have no errors

    Examples:
      | case              |
      | xhr               |
      | file-reader       |
      | abort             |
      | intersection      |
      | resize            |
      | module-syntax     |
      | module-export     |
      | iframe-throw      |
      | iframe-syntax     |
      | iframe-src-throw  |
      | iframe-src-syntax |
      | silenced          |
