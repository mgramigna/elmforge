library ChoiceRepeatedAlternativeArgument

parameter Both Choice<Tuple { at Choice<Integer, String> }, Tuple { at Integer }>

define function Id(item Tuple { at Choice<Integer, String> }): item

define Call: Id(Tuple { at: Both.at })
