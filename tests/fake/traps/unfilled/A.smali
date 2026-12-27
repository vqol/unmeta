.class public LA;
.super Ljava/lang/Object;
.field static n:I
.method public static show()Ljava/lang/String;
    .locals 1
    sget v0, LA;->n:I
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
.method public static test()V
    .locals 1
    invoke-static {}, LA;->show()Ljava/lang/String;
    return-void
.end method
