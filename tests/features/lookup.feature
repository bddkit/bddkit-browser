Feature: one lookup table for every browser

  # The expressions live on the page: a step argument cannot hold a double
  # quote. Chrome answers with its own XPath, Obscura with the plugin's.
  Scenario Outline: <key>
    Given I am on "/xpath"
    When I read the "content" attribute of "meta[name='<key>']" as "x"
    And I read the "data-id" attribute of "xpath=<<x>>" as "found"
    Then variable "found" should be equal to "<id>"

    Examples:
      | key | id |
      | link-exact | new-order |
      | link-partial | new-order |
      | link-image | logo-link |
      | button-exact | send |
      | button-partial | send-later |
      | button-quotes | pay |
      | field-attribute | email |
      | field-label | phone |
      | field-label-partial | address |
      | field-inside-label | inside |
      | option | latvia |
      | text | a77 |
      | ancestor | inside-label |
      | ancestor-or-self | inside-label |
      | following | address |
      | preceding | edit3 |
      | preceding-sibling | a3 |
      | following-sibling | send-later |
      | parent-short | n5 |
      | parent | logo-link |
      | self | country |
      | child | new-order |
      | descendant | email |
      | descendant-or-self | latvia |
      | attribute-axis | a12 |
      | namespace-axis | country |
      | svg-by-name | drawing |
      | following-attribute | n1 |
      | preceding-attribute | pay |
      | nested-path | edit12 |
      | last | edit1000 |
      | mod | a300 |
      | absolute | new-order |
      | upper-case | phone |
      | union | send |
      | unary-minus | a5 |
      | div | a51 |
      | relational | a9 |
      | not-equal | a2 |
      | absolute-in-predicate | a6 |
      | count | a99 |
      | contains-not | a11 |
      | substring | a17 |
      | substring-after | a42 |
      | substring-before | a5 |
      | string-length | n100 |
      | translate | edit7 |
      | concat | a8 |
      | string | a13 |
      | name | notes |
      | id | phone |
      | lang | british |
      | text-node | edit5 |
      | node-test | latvia |

  Scenario: the attribute, not the property
    Given I am on "/xpath"
    When I read the "href" attribute of "xpath=//a[.='New order']" as "href"
    Then variable "href" should be equal to "orders/new"
    When I read the "disabled" attribute of "#ins" as "disabled"
    Then variable "disabled" should be equal to "true"
    When I read the "hidden" attribute of "[data-id=british]" as "hidden"
    Then variable "hidden" should be equal to "true"

  Scenario: CSS finds the first match
    Given I am on "/xpath"
    When I read the "data-id" attribute of "select > option[value]" as "found"
    Then variable "found" should be equal to "latvia"

  Scenario: text= and the dump of one element
    Given I am on "/xpath"
    When I read the "data-id" attribute of "text=row 77" as "found"
    Then variable "found" should be equal to "a77"
    And I dump the DOM of "xpath=//a[.='New order']"
