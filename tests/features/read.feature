Feature: element text, visibility and state mean the same on every browser

  Background:
    Given I am on "/read"

  Scenario: text as shown on the screen
    Then the page should contain "SIGN IN as Guest decoy all quiet"
    And the page should contain "Ann Oneil: 2nd OrdEr, Élan (New)"
    And the page should contain "A Block Link"
    And the page should contain "LATVIA ESTONIA"
    And the page should contain "escaped the clip"
    And the page should not contain "SECRET"
    And the page should not contain "Sign in"
    And the "#upper" element should contain "SIGN IN as Guest"
    And the "#upper" element should not contain "sign in"
    And the "#lower" element should contain "all quiet"
    And the "#button" element should contain "SIGN IN"
    And the "#mixed" element should contain "Shown againtext"
    And the "#secret" element should not contain "SECRET"

  Scenario Outline: the exact text of <selector>
    When I read the "<selector>" element text as "text"
    Then variable "text" should match "^<text>$"

    Examples:
      | selector | text |
      | #upper | SIGN IN as Guest |
      | #title | Ann Oneil: 2nd OrdEr, Élan \\(New\\) |
      | #paragraphs | First paragraph\\.\\nSecond paragraph\\.\\nAfter a break\\. |
      | #table | Item Count\\nApples 3 |
      | #pre | two  spaces\\n  indented |
      | #kept | kept   spaces\\nnext |
      | #lines | one space\\nnext |
      | #nbsp | no  break |
      | #list | alpha\\nbeta |
      | #country | LATVIA\\nESTONIA |
      | #secret |  |
      | #collapsed |  |
      | #around-image |  |
      | #shadow-card | Shadow title slotted text |
      | #shadow-muted | muted card |

  Scenario Outline: <selector> is visible
    Then the "<selector>" element should be visible

    Examples:
      | selector |
      | #heading |
      | #seen-again |
      | #zero-overflowing |
      | #escaped |
      | #scrolled |
      | #far |
      | #contents |
      | #country option[value=ee] |
      | #around-image |
      | #beside-image |
      | #around-box |
      | #around-block |
      | #in-card |
      | #seen-link |
      | #wrapper |
      | #shadow-card |

  Scenario Outline: <selector> is not visible
    Then the "<selector>" element should not be visible

    Examples:
      | selector |
      | #secret |
      | #secret-unseen |
      | #secret-faded |
      | #in-gone |
      | #in-faded |
      | #in-unseen |
      | #nothing |
      | #zero-clipped |
      | #collapsed |
      | #collapsed-link |
      | #cut |
      | #off-left |
      | #off-top |
      | #hidden-input |
      | #empty |
      | #contents-gone |
      | #contents-unseen |
      | #drawer |
      | #in-drawer |
      | #reader-only |
      | #not-there |

  Scenario Outline: <selector> is within what clips it
    Given I am on "/clip"
    Then the "<selector>" element should be visible

    Examples:
      | selector |
      | #inside |
      | #in-grandparent |
      | #deep-inside |

  Scenario Outline: <selector> is cut off
    Given I am on "/clip"
    Then the "<selector>" element should not be visible

    Examples:
      | selector |
      | #outside |
      | #in-panel |
      | #on-bottom |
      | #on-right |
      | #deep-outside |

  Scenario Outline: <selector> is in the window with overflow on <on>
    Given I am on "/clip/<on>"
    Then the "<selector>" element should be visible

    Examples:
      | on | selector |
      | body | #near |
      | body | #below |
      | root | #near |
      | both | #near |
      | both | #below |

  Scenario Outline: <selector> is past the window with overflow on <on>
    Given I am on "/clip/<on>"
    Then the "<selector>" element should not be visible

    Examples:
      | on | selector |
      | body | #past-right |
      | root | #past-right |
      | root | #below |
      | both | #past-right |
      | body | #outside |
      | root | #outside |
      | both | #outside |

  Scenario: the live state, not the attribute
    Then the "Name" field should contain "typed by the page"
    And the "Country" field should contain "ee"
    And the "News" checkbox should be checked
    And the "Terms" checkbox should be unchecked

  # About 7,000 elements: the e2e test times this text.
  Scenario: the text of a large page
    Given I am on "/xpath"
    Then the page should contain "row 1000"
