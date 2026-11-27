library T version '1'
define function "ToList"(Object Any): if Object is null then List{} else List{Object}
define NumsUnionStr: List{1, 2, 3} union ToList('s')
