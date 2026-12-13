class Unconstructable {
	constructor() {
		throw new Error("This class can never be constructed through normal means.");
	}
}

function main() {
	new Unconstructable();
}