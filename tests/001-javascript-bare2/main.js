function foo() {
	bar();
}

function bar() {
	baz();
}

function baz() {
	throw new Error("This function always errors and must be caught!");
}