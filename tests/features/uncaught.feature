Feature: each way a page fails is one error in the console

  Scenario Outline: one failure, one entry
    Given I am on "/errors/<case>"
    And I expect the next assertion to pass within "5" seconds
    Then the "#mark" element should contain "ran"
    And the browser console should have no errors

    Examples:
      | case             |
      | inline           |
      | syntax           |
      | timer            |
      | frame            |
      | listener         |
      | microtask-error  |
      | microtask-string |
      | rejection-error  |
      | rejection-string |
      | async            |
      | module           |
      | inserted-module  |
      | import           |
      | worker           |
      | console          |

  Scenario: the listener outlives a navigation
    Given I am on "/errors/caught"
    And I am on "/errors/rejection-error"
    Then the browser console should have no errors

  # No eventual assertion before the last step: looking at the page would let
  # the events out by itself.
  Scenario: a rejection while a long timer is pending
    Given I am on "/errors/pending"
    Then the browser console should have no errors
