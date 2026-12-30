Feature: the requests the page sent, on both browsers

  Scenario: a form that posts and is redirected
    Given I am on "/network"
    When I press "Post"
    Then the page should contain "Landed"
    And the browser should have sent a "POST" request to "/network/post"
    And the last request to "/network/landing" should have status "200"

  Scenario: a link through two redirects
    Given I am on "/network"
    When I follow "Two redirects"
    Then the page should contain "Landed"
    And the browser should have sent a "GET" request to "/network/a"
    And the last request to "/network/landing" should have status "200"
    When I read the status of the last request to "/network/landing" as "landed"
    Then variable "landed" should be equal to "200"

  Scenario: fetch, a 404 and a 500
    Given I am on "/network"
    When I press "Fetch"
    And I expect the next assertion to pass within "5" seconds
    Then the page should contain "fetched"
    And the browser should have sent a "GET" request to "/network/data"
    And the browser should have sent a "POST" request to "/network/data"
    And I expect the next assertion to pass within "5" seconds
    And the last request to "/network/data" should have status "201"
    And I expect the next assertion to pass within "5" seconds
    And the last request to "/network/missing" should have status "404"
    And I expect the next assertion to pass within "5" seconds
    And the last request to "/network/broken" should have status "500"

  Scenario: a request that is never answered is seen
    Given I am on "/network"
    When I press "Hang"
    And I expect the next assertion to pass within "5" seconds
    Then the browser should have sent a "POST" request to "/network/hang"

  Scenario: a connection that is refused
    Given I am on "/network"
    When I press "Refuse"
    And I expect the next assertion to pass within "5" seconds
    Then the page should contain "refused"
    And the browser should have sent a "GET" request to "/network/refused"

  Scenario: an attached file arrives whole
    Given I am on "/network"
    When I attach the file "/etc/hosts" to "upload-file"
    And I read the "#size" element text as "size"
    And I press "Upload"
    Then the page should contain "Uploaded"
    When I read the "#received" element text as "received"
    Then variable "received" should be equal to "<<size>>"
