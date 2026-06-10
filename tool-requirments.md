I want to make a cli based market browser for the flatmmo general market. This should aim to be a polished modern cli tuis for users of tools like helix, nvim, yazi, btop, bottom, etc. This is going to be inspired by projects like helix editor, yazi, bloomberg terminal.

the public api can be found here
https://market.flatmmo.com/market/listing/all/
https://market.flatmmo.com/market/listing/{item_name}
https://market.flatmmo.com/market/listing/history/{item_name}/?date_start=YYYY-MM-DD&date_end=YYYY-MM-DD

the item list can be found here:
https://flatmmo.com/data/items.json

item images at:
https://flatmmo.com/images/items/{item-name}.png
i.e.
https://flatmmo.com/images/items/ancient_sword.png

item crafting recipe can be found at:
https://flatmmo.com/data/make-items.json

the monsters and drops can be found here
https://flatmmo.com/data/monsters.json

images
https://flatmmo.com/images/npcs/{monster-name}_stand1.png

There should be three main components, the item browser, the mob browser, the market browser. 
The browser should have a control experience like yazi or ranger where the are mutiple panes and it shows a preview of the next pane for digging in. It should have vim controls, make it polished using nerd fonts for icons. There should be a fuzzy find search accessed with the hot key space bar f. the space bar should work like the leader key in helix editor where it brings up a pane that shows hints for all the leader key hotkeys. Consider using nucleo for the fzf
The detail view for an item should have charts showing pricing history and other relevant trading stats along with drop sources and flavor text. It should also show if the item is craftable or used in crafting.
There should be a market live view that presents a btop like overview of recently posted orders and sales. This should be like a feed and show recent trends.

Display images of the items if the terminal supports it.

The data should be heavily cached and avoid hammering the api. This is an indie dev project and we should be respectful of usage.

A nice to have would be the ability to have this run in a wasm browser that can be deployed as a static site to cloudflare pages for demo purposes.
