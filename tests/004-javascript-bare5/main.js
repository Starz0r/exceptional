function foo() {
	bar();
}

function bar() {
	try {
		baz();
	} catch (e) {
		throw e;
	}
}

function baz() {
	throw new Error("This function always errors.");
}