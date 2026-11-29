% A deliberately minimal local class file, used to exercise macro inlining.
\NeedsTeXFormat{LaTeX2e}
\ProvidesClass{myuniversity}[2026/01/01 Departmental report class]
\LoadClass{article}

\newcommand{\universityname}{The University of Ferrite}
\newcommand{\deptname}{Computing and Typesetting}
\newcommand{\grad}{\nabla}

\newcommand{\pd}[2]{\frac{\partial #1}{\partial #2}}
\newcommand{\vect}[1]{\mathbf{#1}}
\newcommand{\norm}[1]{\left\lVert #1 \right\rVert}
