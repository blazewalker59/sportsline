# A shared win is drawn on the Viewer's own device

A Viewer can share a won Prediction as an image. It carries what they staked and made, so where it's made and kept matters more than for a link preview.

## Decision

**The server never makes or keeps the image.** An image address, even an unguessable one, gets cached, logged and forwarded. A browser draws it on a canvas and an iPhone with CoreText, and the file goes straight to the system's share sheet.

**The server says where each thing goes.** `poster.ts` turns a won Prediction into boxes and lines of text at fixed places, sent only to its signed-in Viewer with the Prediction's detail (`share`). Both clients carry the same marks out, so there's one layout and one set of words, and a change to either reaches installed apps. The price is that a client must know every kind of mark: a new kind needs new clients first.

**Without amounts means without.** The two images with no money are laid out on their own, not covered over, so nothing in the file says an amount.

**Only a certain profit.** It's offered for a settled win whose every Leg won and which paid $1 a contract, with nothing sold early, and that known: a count not read yet is no. One cashed out has it too, once none of it is left: straight away when all of it was sold, though its Games play on, and when the rest has settled if part of it was, if all of it together made money. It says "Cashed out" or "Partly cashed out", and a Leg on it reads "Live", "To play" or "Lost" as it stood. The profit is the Record's own, after fees. A count that doesn't bear the result out is left off the image rather than printed.

**No Kalshi.** No name, logo, account or id is on it, and no Team's logo.
