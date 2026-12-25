Feature: a scenario leaves nothing in the browser

  Scenario: stores on one origin and ends on another
    Given I am on "/storage?store"
    And I expect the next assertion to pass within "5" seconds
    Then the "[data-test=state]" element should contain "stored on localhost: local=v session=v cookie=k=v databases=app"
    When I follow "Other origin"
    And I expect the next assertion to pass within "5" seconds
    Then the "[data-test=state]" element should contain "stored on 127.0.0.1"

  Scenario: finds nothing on either origin
    Given I am on "/storage"
    And I expect the next assertion to pass within "5" seconds
    Then the "[data-test=state]" element should contain "local=- session=- cookie=- databases=- caches=- workers=0"
    When I follow "Other origin"
    And I expect the next assertion to pass within "5" seconds
    Then the "[data-test=state]" element should contain "local=- session=- cookie=- databases=- caches=- workers=0"

  Scenario: stores and ends on the same origin
    Given I am on "/storage?store"
    And I expect the next assertion to pass within "5" seconds
    Then the "[data-test=state]" element should contain "stored on localhost: local=v session=v cookie=k=v databases=app"

  Scenario: finds no database on the same origin
    Given I am on "/storage"
    And I expect the next assertion to pass within "5" seconds
    Then the "[data-test=state]" element should contain "local=- session=- cookie=- databases=- caches=- workers=0"
