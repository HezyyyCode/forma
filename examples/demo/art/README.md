# Demo artwork

The [pack builder](../src/art/illustrations.rs) crops and scales three illustrations generated with ImageGen. Forma draws the labels, controls, contours, markers and glints at runtime.

| Source | Layout | Content |
| --- | --- | --- |
| [destinations.png](destinations.png) | Three square cells in a transparent row | Sky Islands, Ember Peaks and Sunlit Harbor, from left to right |
| [objects.png](objects.png) | Transparent 3 × 3 grid | Snake, palette, trophy, map, crystal tree, chest, chart, scroll and musical notes in [catalog order](../src/demo/catalog.rs) |
| [map.png](map.png) | Top-down 5:4 landscape | An archipelago with bridges and paths around a central arch and red maple |

Keep each miniature centered in its cell with transparent margins. Use the same isometric perspective and lighting across both sheets. Leave the map unmarked so players can pan and place their own pins. Keep replacement artwork free of text, UI frames and recognizable game assets.
