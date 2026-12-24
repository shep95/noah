Draw this project's architecture on asherin.board.

- read enough of the project to know its main parts and how they connect: the readme, the manifests (Cargo.toml, package.json, go.mod and the like), the top-level folders and the entry points. don't read every file.
- a part is something a newcomer would name: a crate, a package, a service, an app, a store, or a folder that does one job. group small ones together; aim for 5 to 15 parts and at most 40.
- link a part to what it calls, uses or depends on, with a word or two on the link when it isn't obvious ("reads", "publishes to").
- draw it with the board tool's `diagram` action, titled with the project's name. give each part a short label and, where it helps, a note of a few words saying what it does. don't place shapes by hand.
- then say in two or three lines what you drew, what you left out, and that it's on the board in the board room.
